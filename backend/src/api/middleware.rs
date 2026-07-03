//! Lightweight, dependency-free HTTP middleware.
//!
//! - A per-IP fixed-window rate limiter, held entirely in memory. It is meant as
//!   a cheap first line of defence against a single noisy client; a real
//!   multi-instance deploy should still sit behind a proxy/CDN limiter.
//! - The limiter prunes stale buckets opportunistically so the map does not grow
//!   without bound.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::{ConnectInfo, State};
use axum::http::{Request, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use tokio::sync::Mutex;

/// Hard ceiling on tracked IP buckets. Pruning already reclaims expired buckets
/// once per window, but within a single window an attacker rotating source IPs
/// could insert one bucket per distinct IP. This caps that growth: once the map
/// is full, new IPs are allowed through untracked rather than consuming memory —
/// bounding worst-case footprint without ever falsely blocking a legitimate
/// client (which would already hold a bucket).
const MAX_BUCKETS: usize = 100_000;

/// Per-IP fixed-window counter. Shared (cloned cheaply) into the middleware.
#[derive(Clone)]
pub struct RateLimiter {
    inner: Arc<Mutex<Inner>>,
    /// Requests allowed per window per IP. 0 means "disabled".
    limit: u32,
    /// Window length; we use one minute to match `RATE_LIMIT_PER_MIN`.
    window: Duration,
    /// When true, trust `X-Forwarded-For` / `X-Real-IP` for the client IP. Only
    /// safe behind a proxy that sets it; see `Config::trust_proxy_header`.
    trust_proxy: bool,
    /// Trusted proxy hops; the client IP is this many `X-Forwarded-For` entries from
    /// the right. See `Config::trusted_proxy_hops`. Only used when `trust_proxy`.
    trusted_hops: usize,
}

struct Inner {
    buckets: HashMap<IpAddr, Bucket>,
    /// When we last walked the map dropping expired buckets.
    last_prune: Instant,
}

/// One client's counter for the current window.
struct Bucket {
    /// Start of the window this count belongs to.
    window_start: Instant,
    count: u32,
}

impl RateLimiter {
    /// `limit` requests per minute per IP. A `limit` of 0 disables enforcement.
    /// `trust_proxy` controls whether the client IP is taken from forwarding
    /// headers (only when behind a trusted proxy) or the TCP peer. `trusted_hops`
    /// is how many `X-Forwarded-For` entries to count from the right (>= 1).
    pub fn per_minute(limit: u32, trust_proxy: bool, trusted_hops: usize) -> Self {
        Self {
            inner: Arc::new(Mutex::new(Inner {
                buckets: HashMap::new(),
                last_prune: Instant::now(),
            })),
            limit,
            window: Duration::from_secs(60),
            trust_proxy,
            trusted_hops: trusted_hops.max(1),
        }
    }

    /// Record a hit for `ip`; return `true` if it is within budget.
    async fn check(&self, ip: IpAddr) -> bool {
        if self.limit == 0 {
            return true;
        }
        let now = Instant::now();
        let mut inner = self.inner.lock().await;

        // Opportunistic pruning: every window length, drop buckets whose window
        // has fully elapsed so an attacker rotating IPs cannot grow the map forever.
        if now.duration_since(inner.last_prune) >= self.window {
            let window = self.window;
            inner
                .buckets
                .retain(|_, b| now.duration_since(b.window_start) < window);
            inner.last_prune = now;
        }

        let window = self.window;
        // Memory ceiling: if the map is full and this is a brand-new IP, do a
        // forced sweep; if it is still full, let the request through untracked so
        // the map cannot grow past the cap.
        if !inner.buckets.contains_key(&ip) && inner.buckets.len() >= MAX_BUCKETS {
            inner
                .buckets
                .retain(|_, b| now.duration_since(b.window_start) < window);
            inner.last_prune = now;
            if inner.buckets.len() >= MAX_BUCKETS {
                return true;
            }
        }
        let entry = inner.buckets.entry(ip).or_insert(Bucket {
            window_start: now,
            count: 0,
        });
        if now.duration_since(entry.window_start) >= window {
            // New window: reset.
            entry.window_start = now;
            entry.count = 0;
        }
        entry.count += 1;
        entry.count <= self.limit
    }
}

/// Resolve the client IP for rate limiting. When `trust_proxy` is set, take the
/// `X-Forwarded-For` entry `trusted_hops` positions from the RIGHT (each trusted
/// proxy appends the address it saw, so the right-most entries are the ones our own
/// infrastructure added and can be trusted), then `X-Real-IP`; otherwise, and on
/// any parse failure, fall back to the TCP peer. Without `trust_proxy` these headers
/// are ignored entirely.
///
/// Counting from the LEFT would be a rate-limit bypass: the left-most entry is
/// whatever the client sent, so a client could put a random address there and mint
/// a fresh bucket on every request. This mirrors the web tier's hops-from-the-right
/// model (`web/lib/ratelimit.ts`).
fn client_ip(
    trust_proxy: bool,
    trusted_hops: usize,
    headers: &axum::http::HeaderMap,
    peer: IpAddr,
) -> IpAddr {
    if !trust_proxy {
        return peer;
    }
    if let Some(xff) = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok()) {
        let hops: Vec<&str> = xff
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        if !hops.is_empty() {
            // `hops.len() - min(trusted_hops, len)` clamps so that when the header has
            // fewer entries than configured hops we take the left-most present (the
            // furthest-upstream address the chain recorded) rather than panicking.
            let idx = hops.len() - trusted_hops.max(1).min(hops.len());
            if let Ok(ip) = hops[idx].parse::<IpAddr>() {
                return ip;
            }
        }
    }
    if let Some(real) = headers.get("x-real-ip").and_then(|v| v.to_str().ok()) {
        if let Ok(ip) = real.trim().parse::<IpAddr>() {
            return ip;
        }
    }
    peer
}

/// Axum middleware applying the per-IP limiter. Returns `429` when over budget.
pub async fn rate_limit(
    State(limiter): State<RateLimiter>,
    ConnectInfo(addr): ConnectInfo<std::net::SocketAddr>,
    req: Request<axum::body::Body>,
    next: Next,
) -> Response {
    let ip = client_ip(
        limiter.trust_proxy,
        limiter.trusted_hops,
        req.headers(),
        addr.ip(),
    );
    if limiter.check(ip).await {
        next.run(req).await
    } else {
        (
            StatusCode::TOO_MANY_REQUESTS,
            "rate limit exceeded; slow down",
        )
            .into_response()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderMap;

    fn hdrs(xff: &str) -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert("x-forwarded-for", xff.parse().unwrap());
        h
    }

    const PEER: IpAddr = IpAddr::V4(std::net::Ipv4Addr::new(10, 0, 0, 1));

    #[test]
    fn ignores_forwarded_header_when_not_trusted() {
        // Untrusted: the header must never influence the bucket, else any client
        // spoofs its way to a fresh limiter bucket.
        let ip = client_ip(false, 1, &hdrs("1.2.3.4"), PEER);
        assert_eq!(ip, PEER);
    }

    #[test]
    fn takes_entry_one_hop_from_the_right() {
        // One trusted proxy appends the real client: `<spoof>, <realclient>`. The
        // right-most entry is the one our proxy added and is authoritative.
        let ip = client_ip(true, 1, &hdrs("9.9.9.9, 203.0.113.7"), PEER);
        assert_eq!(ip, "203.0.113.7".parse::<IpAddr>().unwrap());
    }

    #[test]
    fn spoofed_left_entry_cannot_mint_fresh_buckets() {
        // Same trusted client, two different attacker-chosen left entries must
        // resolve to the SAME IP (the appended right-most one), so rotating the
        // spoofed value does not evade the limiter.
        let a = client_ip(true, 1, &hdrs("evil-1, 203.0.113.7"), PEER);
        let b = client_ip(true, 1, &hdrs("evil-2, 203.0.113.7"), PEER);
        assert_eq!(a, b);
        assert_eq!(a, "203.0.113.7".parse::<IpAddr>().unwrap());
    }

    #[test]
    fn two_hops_counts_two_from_the_right() {
        // Two trusted proxies (CDN + ingress) each append one entry, so the client
        // as recorded by the outermost trusted hop is 2 from the right. Here that is
        // `9.9.9.9`; the left-most `198.51.100.5` is an untrusted client-supplied
        // prefix that must be ignored.
        let ip = client_ip(true, 2, &hdrs("198.51.100.5, 9.9.9.9, 8.8.8.8"), PEER);
        assert_eq!(ip, "9.9.9.9".parse::<IpAddr>().unwrap());
    }

    #[test]
    fn more_hops_than_entries_clamps_to_leftmost_present() {
        // Misconfigured (hops > entries): fall back to the furthest-upstream entry
        // present rather than panicking on an out-of-range index.
        let ip = client_ip(true, 5, &hdrs("198.51.100.5"), PEER);
        assert_eq!(ip, "198.51.100.5".parse::<IpAddr>().unwrap());
    }

    #[test]
    fn falls_back_to_peer_on_unparseable_forwarded() {
        let ip = client_ip(true, 1, &hdrs("not-an-ip"), PEER);
        assert_eq!(ip, PEER);
    }
}
