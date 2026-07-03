import { NextResponse } from 'next/server';
import { custodianBase } from '@/lib/config';
import { errorMessage } from '@/lib/errors';
import { clientIp, rateLimit, ATTESTATION_LIMIT } from '@/lib/ratelimit';

// Public proxy for the backend's reserve-audit view: the reserve accounts, their
// last snapshotted balances, a direct Horizon URL to re-read each one, and the
// attestation's bound reserve sequence. The whole point is third-party
// verifiability — the client re-reads the accounts itself, so this route only
// relays the backend's DB-only assembly and holds no chain or database access.
export const runtime = 'nodejs';
export const dynamic = 'force-dynamic';

export async function GET(req: Request) {
  if (!rateLimit(`reserves-audit:${clientIp(req)}`, ATTESTATION_LIMIT)) {
    return NextResponse.json({ error: 'too many requests' }, { status: 429 });
  }

  try {
    const res = await fetch(`${custodianBase()}/reserves/audit`, {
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
    console.error('reserves-audit: upstream request failed:', errorMessage(e));
    return NextResponse.json({ error: 'Upstream service unavailable' }, { status: 502 });
  }
}
