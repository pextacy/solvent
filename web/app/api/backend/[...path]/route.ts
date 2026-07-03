import { NextResponse } from 'next/server';
import { backendUrl } from '@/lib/config';
import { errorMessage } from '@/lib/errors';
import { clientIp, rateLimit, BACKEND_LIMIT } from '@/lib/ratelimit';

// Authenticated passthrough to the Solvent backend's /v1 API. This is what the
// operator/admin console talks to: the client supplies a Bearer API key, this
// route forwards it verbatim and the BACKEND enforces auth and scope — the proxy
// never holds or checks credentials itself. It exists so the browser never has to
// know the backend's address, and so every backend capability is reachable from
// the UI without a bespoke route per endpoint.
export const runtime = 'nodejs';
export const dynamic = 'force-dynamic';

// Only the two public-facing /v1 namespaces may be reached, and no path may climb
// out of them. This keeps the proxy from being a general-purpose SSRF surface.
const ALLOWED_PREFIXES = ['custodians', 'admin'];

// Hard cap on the forwarded request body. The backend already enforces its own
// 4 MiB limit, but the proxy buffers the body in memory before forwarding, so it
// must reject oversized payloads itself rather than become a memory-exhaustion
// vector. 1 MiB comfortably fits the largest legitimate console payload.
const MAX_BODY_BYTES = 1024 * 1024;

// Upper bound on a single upstream call. Without it a hung backend connection
// would hold this request (and a server worker) open indefinitely. Set above the
// backend's own slow paths (the `stellar` CLI cap is ~45s, Horizon ~30s) so a
// legitimate live read/snapshot is never aborted, while a genuinely stuck upstream
// is still shed instead of hanging forever.
const UPSTREAM_TIMEOUT_MS = 60_000;

type Ctx = { params: Promise<{ path: string[] }> };

async function forward(req: Request, ctx: Ctx, method: string): Promise<Response> {
  if (!rateLimit(`backend:${clientIp(req)}`, BACKEND_LIMIT)) {
    return NextResponse.json({ error: 'too many requests' }, { status: 429 });
  }

  const { path } = await ctx.params;
  if (!Array.isArray(path) || path.length === 0) {
    return NextResponse.json({ error: 'missing path' }, { status: 400 });
  }
  if (path.some((seg) => seg === '..' || seg === '.' || seg === '' || seg.includes('/'))) {
    return NextResponse.json({ error: 'invalid path' }, { status: 400 });
  }
  if (!ALLOWED_PREFIXES.includes(path[0])) {
    return NextResponse.json({ error: 'path not allowed' }, { status: 403 });
  }

  const auth = req.headers.get('authorization');
  // The `admin` namespace is never public: reject keyless requests at the edge so
  // the public web app cannot be used as an unauthenticated probe / brute-force
  // surface against custodian onboarding and key management. The `custodians`
  // namespace mixes public reads (coverage, attestations, reserves) with
  // key-gated operator actions, so those are forwarded and the backend enforces
  // auth per route.
  if (path[0] === 'admin' && !auth) {
    return NextResponse.json({ error: 'authorization required' }, { status: 401 });
  }

  // Reject oversized bodies before buffering them (defence in depth alongside the
  // backend's own limit). Trust the declared length when present; otherwise the
  // read below is still bounded by the platform's body size.
  const declaredLen = Number(req.headers.get('content-length') ?? '0');
  if (Number.isFinite(declaredLen) && declaredLen > MAX_BODY_BYTES) {
    return NextResponse.json({ error: 'payload too large' }, { status: 413 });
  }

  const search = new URL(req.url).search;
  const target = `${backendUrl()}/v1/${path.map(encodeURIComponent).join('/')}${search}`;

  const headers: Record<string, string> = { accept: 'application/json' };
  if (auth) headers.authorization = auth;

  let body: string | undefined;
  if (method !== 'GET' && method !== 'DELETE') {
    const raw = await req.text();
    if (raw.length > MAX_BODY_BYTES) {
      return NextResponse.json({ error: 'payload too large' }, { status: 413 });
    }
    if (raw) {
      body = raw;
      headers['content-type'] = 'application/json';
    }
  }

  try {
    const res = await fetch(target, {
      method,
      headers,
      body,
      cache: 'no-store',
      signal: AbortSignal.timeout(UPSTREAM_TIMEOUT_MS),
    });
    const text = await res.text();
    // Pass the backend's status and JSON body straight through. The backend
    // already returns structured { error } bodies for failures.
    //
    // This proxy can carry authenticated, per-tenant data (API-key listings,
    // custodian config, proof-run logs), so mark it uncacheable and key any cache
    // on Authorization — never let a browser or shared/CDN cache serve one tenant's
    // response to another.
    return new NextResponse(text || '{}', {
      status: res.status,
      headers: {
        'content-type': 'application/json',
        'cache-control': 'no-store, private',
        vary: 'Authorization',
      },
    });
  } catch (e) {
    console.error('backend proxy: upstream request failed:', errorMessage(e));
    return NextResponse.json({ error: 'Upstream service unavailable' }, { status: 502 });
  }
}

export function GET(req: Request, ctx: Ctx) {
  return forward(req, ctx, 'GET');
}
export function POST(req: Request, ctx: Ctx) {
  return forward(req, ctx, 'POST');
}
export function PUT(req: Request, ctx: Ctx) {
  return forward(req, ctx, 'PUT');
}
export function DELETE(req: Request, ctx: Ctx) {
  return forward(req, ctx, 'DELETE');
}
