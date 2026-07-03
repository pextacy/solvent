/** @type {import('next').NextConfig} */

// Security response headers applied to every route. The operator console keeps an
// API key in sessionStorage, so the priority is (a) denying framing/clickjacking,
// (b) a CSP tight enough that an injected script cannot run or exfiltrate, and
// (c) HSTS so the Bearer key never rides a downgraded connection.
//
// The app uses a small amount of inline <style> (globals.css is imported, but
// Next injects some inline styles for fonts/critical CSS), so style-src allows
// 'unsafe-inline'. Scripts are restricted to same-origin plus the inline runtime
// Next requires; in PRODUCTION we deliberately do NOT allow 'unsafe-eval'.
//
// Next.js DEV ONLY: React Fast Refresh / webpack HMR evaluate code via `eval`, and
// the HMR client opens a websocket. A CSP without 'unsafe-eval' (and a ws: source)
// blocks the dev runtime entirely, so the page never hydrates. We relax those two
// directives in development only; the production CSP stays strict (no eval, no ws).
const isDev = process.env.NODE_ENV !== 'production';

const csp = [
  "default-src 'self'",
  "base-uri 'self'",
  "form-action 'self'",
  "frame-ancestors 'none'",
  "object-src 'none'",
  "img-src 'self' data:",
  "font-src 'self' data:",
  "style-src 'self' 'unsafe-inline'",
  isDev ? "script-src 'self' 'unsafe-inline' 'unsafe-eval'" : "script-src 'self' 'unsafe-inline'",
  isDev ? "connect-src 'self' ws:" : "connect-src 'self'",
  "upgrade-insecure-requests",
].join('; ');

const securityHeaders = [
  { key: 'Content-Security-Policy', value: csp },
  { key: 'Strict-Transport-Security', value: 'max-age=63072000; includeSubDomains; preload' },
  { key: 'X-Frame-Options', value: 'DENY' },
  { key: 'X-Content-Type-Options', value: 'nosniff' },
  { key: 'Referrer-Policy', value: 'strict-origin-when-cross-origin' },
  { key: 'Permissions-Policy', value: 'camera=(), microphone=(), geolocation=(), browsing-topics=()' },
  { key: 'X-DNS-Prefetch-Control', value: 'off' },
];

const nextConfig = {
  poweredByHeader: false,
  async headers() {
    return [{ source: '/:path*', headers: securityHeaders }];
  },
};

export default nextConfig;
