//! Webhook signing and target validation.
//!
//! Outbound webhook payloads are HMAC-SHA256 signed with the endpoint's secret so
//! a receiver can verify the delivery is authentic and unmodified. Endpoint URLs
//! are validated at registration to a public HTTPS target, rejecting loopback,
//! private, and cloud-metadata addresses — a basic SSRF guard, since the
//! dispatcher makes an authenticated server-side request to operator-supplied
//! URLs. (DNS-rebinding is out of scope and documented; the literal-IP and
//! localhost checks here block the common cases.)

use hmac::{Hmac, Mac};
use sha2::Sha256;

type HmacSha256 = Hmac<Sha256>;

/// The signature header name receivers verify.
pub const SIGNATURE_HEADER: &str = "X-Solvent-Signature";
/// Carries the event type (e.g. `solvency.alert`).
pub const EVENT_HEADER: &str = "X-Solvent-Event";
/// Carries the unique delivery id (for idempotent receivers).
pub const DELIVERY_HEADER: &str = "X-Solvent-Delivery";

/// Sign `body` with `secret`, returning the header value `sha256=<hex>`. The
/// receiver recomputes `HMAC-SHA256(secret, raw_body)` and compares.
pub fn sign(secret: &str, body: &[u8]) -> String {
    let mut mac =
        HmacSha256::new_from_slice(secret.as_bytes()).expect("HMAC accepts a key of any length");
    mac.update(body);
    let tag = mac.finalize().into_bytes();
    format!("sha256={}", hex::encode(tag))
}

/// The result of a single delivery attempt — no database side effects, so both
/// the dispatcher worker and the synchronous "send test" endpoint share it.
pub struct DeliveryOutcome {
    /// HTTP status of the response, if a response was received.
    pub status: Option<u16>,
    /// Whether the response was a 2xx.
    pub ok: bool,
    /// A human-readable error when the attempt did not succeed.
    pub error: Option<String>,
}

/// Sign `body` with `secret` and POST it to `url`, attaching the signature, event,
/// and delivery headers. Pure transport: the caller records the outcome. The
/// `client` should be built with a timeout and `redirect::Policy::none()` (a 3xx
/// to an internal target would sidestep the registration-time SSRF guard).
pub async fn post_signed(
    client: &reqwest::Client,
    url: &str,
    secret: &str,
    event_type: &str,
    delivery_id: &str,
    body: Vec<u8>,
) -> DeliveryOutcome {
    let signature = sign(secret, &body);
    let resp = client
        .post(url)
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .header(SIGNATURE_HEADER, &signature)
        .header(EVENT_HEADER, event_type)
        .header(DELIVERY_HEADER, delivery_id)
        .body(body)
        .send()
        .await;
    match resp {
        Ok(r) => {
            let status = r.status();
            DeliveryOutcome {
                status: Some(status.as_u16()),
                ok: status.is_success(),
                error: if status.is_success() {
                    None
                } else {
                    Some(format!("receiver returned HTTP {}", status.as_u16()))
                },
            }
        }
        Err(e) => DeliveryOutcome {
            status: None,
            ok: false,
            error: Some(e.to_string()),
        },
    }
}

/// Build the HTTP client the dispatcher and the test endpoint use: a short
/// timeout and no redirect-following (a 3xx to an internal target would sidestep
/// the registration-time SSRF guard).
pub fn delivery_client(timeout: std::time::Duration) -> reqwest::Result<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(timeout)
        .redirect(reqwest::redirect::Policy::none())
        .build()
}

/// Why a webhook URL was rejected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UrlError {
    Unparseable,
    NotHttps,
    NoHost,
    PrivateOrLoopback,
}

impl std::fmt::Display for UrlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let msg = match self {
            UrlError::Unparseable => "webhook url is not a valid URL",
            UrlError::NotHttps => "webhook url must use https",
            UrlError::NoHost => "webhook url has no host",
            UrlError::PrivateOrLoopback => {
                "webhook url must be a public address (loopback, private, and \
                 metadata addresses are rejected)"
            }
        };
        f.write_str(msg)
    }
}

/// Validate and normalize a webhook target. Requires `https`, a host, and a
/// non-internal destination. Returns the canonical URL string on success.
pub fn validate_url(raw: &str) -> Result<String, UrlError> {
    let url = reqwest::Url::parse(raw.trim()).map_err(|_| UrlError::Unparseable)?;
    if url.scheme() != "https" {
        return Err(UrlError::NotHttps);
    }
    let host = url.host_str().ok_or(UrlError::NoHost)?;
    if is_internal_host(host) {
        return Err(UrlError::PrivateOrLoopback);
    }
    Ok(url.to_string())
}

/// Whether a host string is an obvious internal/non-routable target. Covers
/// `localhost`, the cloud-metadata host, and literal IPv4/IPv6 addresses in
/// loopback, private, link-local, and unspecified ranges.
fn is_internal_host(host: &str) -> bool {
    let h = host
        .trim_matches(|c| c == '[' || c == ']')
        .to_ascii_lowercase();
    if h == "localhost" || h.ends_with(".localhost") || h == "metadata.google.internal" {
        return true;
    }
    if let Ok(v4) = h.parse::<std::net::Ipv4Addr>() {
        return v4.is_loopback()
            || v4.is_private()
            || v4.is_link_local()
            || v4.is_unspecified()
            || v4.is_broadcast()
            // 169.254.169.254 (cloud metadata) is link-local, already covered;
            // also block the carrier-grade NAT and benchmarking ranges.
            || matches!(v4.octets(), [100, b, _, _] if (64..=127).contains(&b))
            || matches!(v4.octets(), [192, 0, 0, _])
            || matches!(v4.octets(), [192, 0, 2, _]);
    }
    if let Ok(v6) = h.parse::<std::net::Ipv6Addr>() {
        return v6.is_loopback()
            || v6.is_unspecified()
            // Unique-local fc00::/7 and link-local fe80::/10.
            || (v6.segments()[0] & 0xfe00) == 0xfc00
            || (v6.segments()[0] & 0xffc0) == 0xfe80
            // IPv4-mapped: re-check the embedded v4.
            || v6.to_ipv4_mapped().map(|m| m.is_private() || m.is_loopback()).unwrap_or(false);
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signature_is_stable_and_keyed() {
        // Known HMAC-SHA256 vector (RFC 4231 style: key "key", data "The quick
        // brown fox jumps over the lazy dog").
        let sig = sign("key", b"The quick brown fox jumps over the lazy dog");
        assert_eq!(
            sig,
            "sha256=f7bc83f430538424b13298e6aa6fb143ef4d59a14946175997479dbc2d1a3cd8"
        );
        // Different key => different tag.
        assert_ne!(sign("other", b"x"), sign("key", b"x"));
    }

    #[test]
    fn accepts_public_https() {
        assert!(validate_url("https://hooks.example.com/solvent").is_ok());
        // Normalizes (adds trailing slash on bare host).
        assert_eq!(
            validate_url("https://example.com").unwrap(),
            "https://example.com/"
        );
    }

    #[test]
    fn rejects_non_https() {
        assert_eq!(validate_url("http://example.com"), Err(UrlError::NotHttps));
        assert_eq!(validate_url("ftp://example.com"), Err(UrlError::NotHttps));
    }

    #[test]
    fn rejects_internal_targets() {
        for u in [
            "https://localhost/hook",
            "https://127.0.0.1/hook",
            "https://10.0.0.5/hook",
            "https://192.168.1.1/hook",
            "https://172.16.5.5/hook",
            "https://169.254.169.254/latest/meta-data",
            "https://[::1]/hook",
            "https://metadata.google.internal/x",
        ] {
            assert_eq!(
                validate_url(u),
                Err(UrlError::PrivateOrLoopback),
                "should reject {u}"
            );
        }
    }

    #[test]
    fn rejects_garbage() {
        assert_eq!(validate_url("not a url"), Err(UrlError::Unparseable));
    }
}
