import { NextResponse } from 'next/server';
import { custodianBase } from '@/lib/config';
import { errorMessage } from '@/lib/errors';
import { clientIp, rateLimit, ATTESTATION_LIMIT } from '@/lib/ratelimit';

// Public proxy for the backend's solvency SLA / trust score — an aggregation over
// the mirrored on-chain attestation history (solvency rate, streaks, freshness).
// DB-only on the backend, relayed verbatim.
export const runtime = 'nodejs';
export const dynamic = 'force-dynamic';

export async function GET(req: Request) {
  if (!rateLimit(`sla:${clientIp(req)}`, ATTESTATION_LIMIT)) {
    return NextResponse.json({ error: 'too many requests' }, { status: 429 });
  }
  try {
    const res = await fetch(`${custodianBase()}/sla`, {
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
    return NextResponse.json(json);
  } catch (e) {
    console.error('sla: upstream request failed:', errorMessage(e));
    return NextResponse.json({ error: 'Upstream service unavailable' }, { status: 502 });
  }
}
