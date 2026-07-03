// Lightweight in-memory fixed-window per-IP rate limiter. No external deps.
// Note: this is per-process (best-effort) and resets on redeploy/scale-out;
// it blunts abuse from a single client, not a distributed flood.

type Bucket = { count: number; resetAt: number };

const buckets = new Map<string, Bucket>();

// Window length and per-window request caps. The inclusion route triggers an
// on-chain re-verification and enables balance enumeration, so it gets a
// tighter budget than the read-only attestation view.
const WINDOW_MS = 60_000; // 1 minute fixed window
export const INCLUSION_LIMIT = 10; // sensitive: onchain re-verify + enumeration
export const ATTESTATION_LIMIT = 60; // read-only view
export const BACKEND_LIMIT = 120; // authenticated operator/admin console passthrough

// Number of trusted reverse proxies in front of this app (e.g. a CDN + load
// balancer). The client IP is the entry `TRUSTED_PROXY_HOPS` positions from the
// RIGHT of X-Forwarded-For, because each trusted hop appends the address it saw.
// Anything the client itself injects sits to the LEFT and is ignored, so a
// spoofed `X-Forwarded-For` can no longer mint a fresh rate-limit bucket per
// request. Defaults to 1 (a single trusted proxy). Set to 0 only when there is
// NO trusted proxy and the platform-provided socket address is authoritative —
// in that case XFF is not consulted at all.
const TRUSTED_PROXY_HOPS = (() => {
  const n = Number.parseInt(process.env.TRUSTED_PROXY_HOPS ?? '1', 10);
  return Number.isFinite(n) && n >= 0 ? n : 1;
})();

/**
 * Derive the client IP, counting `TRUSTED_PROXY_HOPS` from the right of
 * X-Forwarded-For so client-injected left-hand entries cannot be used to evade
 * the limiter. Falls back to `x-real-ip` (set by the trusted proxy) and finally
 * to a constant so a missing header degrades to a single shared bucket rather
 * than unlimited fresh ones.
 */
export function clientIp(req: Request): string {
  if (TRUSTED_PROXY_HOPS > 0) {
    const xff = req.headers.get('x-forwarded-for');
    if (xff) {
      const hops = xff.split(',').map((h) => h.trim()).filter(Boolean);
      if (hops.length > 0) {
        // The address the outermost trusted proxy observed: count from the right.
        const idx = Math.max(0, hops.length - TRUSTED_PROXY_HOPS);
        const ip = hops[idx];
        if (ip) return ip;
      }
    }
  }
  return req.headers.get('x-real-ip')?.trim() || 'unknown';
}

// Drop expired buckets so the map cannot grow without bound — otherwise a client
// rotating its (spoofable) X-Forwarded-For value on every request would leak a
// bucket each time until the process OOMs. Swept opportunistically, at most once
// per window, so the common path stays O(1).
let lastSweep = 0;
function sweep(now: number): void {
  if (now - lastSweep < WINDOW_MS) return;
  lastSweep = now;
  for (const [k, b] of buckets) {
    if (now >= b.resetAt) buckets.delete(k);
  }
}

/**
 * Returns true when the request is allowed, false when the per-IP window
 * budget is exhausted. `key` namespaces the limiter per route.
 */
export function rateLimit(key: string, limit: number): boolean {
  const now = Date.now();
  sweep(now);
  const bucket = buckets.get(key);
  if (!bucket || now >= bucket.resetAt) {
    buckets.set(key, { count: 1, resetAt: now + WINDOW_MS });
    return true;
  }
  if (bucket.count >= limit) return false;
  bucket.count += 1;
  return true;
}
