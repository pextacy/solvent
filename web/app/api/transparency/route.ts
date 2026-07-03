import { NextResponse } from 'next/server';
import { custodianBase } from '@/lib/config';
import { errorMessage } from '@/lib/errors';
import { clientIp, rateLimit, ATTESTATION_LIMIT } from '@/lib/ratelimit';

// Public proxy for the backend's consolidated transparency report: the current
// solvency verdict, the reserve side with Horizon self-read URLs, a freshness
// status, and an honest disclaimer — one downloadable artifact. The backend
// assembles it DB-only; this route just relays it.
export const runtime = 'nodejs';
export const dynamic = 'force-dynamic';

export async function GET(req: Request) {
  if (!rateLimit(`transparency:${clientIp(req)}`, ATTESTATION_LIMIT)) {
    return NextResponse.json({ error: 'too many requests' }, { status: 429 });
  }

  try {
    const res = await fetch(`${custodianBase()}/transparency`, {
      cache: 'no-store',
      signal: AbortSignal.timeout(30_000),
    });
    const json = await res.json().catch(() => ({}));
    if (!res.ok) {
      return NextResponse.json(
        { error: (json as { error?: string }).error ?? `request failed (${res.status})` },
        { status: 502 },
      );
    }
    // Public, read-only data — allow any origin so the embeddable widget can read
    // it cross-site.
    return NextResponse.json(json, { headers: { 'access-control-allow-origin': '*' } });
  } catch (e) {
    console.error('transparency: upstream request failed:', errorMessage(e));
    return NextResponse.json({ error: 'Upstream service unavailable' }, { status: 502 });
  }
}
