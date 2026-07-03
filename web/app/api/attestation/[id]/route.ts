import { NextResponse } from 'next/server';
import { custodianBase } from '@/lib/config';
import { errorMessage } from '@/lib/errors';
import { clientIp, rateLimit, ATTESTATION_LIMIT } from '@/lib/ratelimit';

// Public proxy for a single attestation by its on-chain id. The aggregate
// `/api/attestation` route serves the latest plus a truncated history; this one
// backs the expandable history row, surfacing the fields the summary drops —
// the full (untruncated) root and prover, the bound reserve sequence, the linked
// ledger id, and when it was mirrored into Neon. Read straight from the backend
// mirror of the contract; this route holds no database or contract access.
export const runtime = 'nodejs';
export const dynamic = 'force-dynamic';

const CACHE_CONTROL = 's-maxage=10, stale-while-revalidate=30';

type Ctx = { params: Promise<{ id: string }> };

export async function GET(req: Request, ctx: Ctx) {
  if (!rateLimit(`attestation:${clientIp(req)}`, ATTESTATION_LIMIT)) {
    return NextResponse.json({ error: 'too many requests' }, { status: 429 });
  }

  const { id } = await ctx.params;
  // The on-chain id is a non-negative integer. Reject anything else before it
  // reaches the backend / chain read.
  if (!/^\d+$/.test(id)) {
    return NextResponse.json({ error: 'invalid attestation id' }, { status: 400 });
  }

  let raw: Record<string, unknown>;
  try {
    const res = await fetch(`${custodianBase()}/attestations/${id}`, {
      cache: 'no-store',
      signal: AbortSignal.timeout(30_000),
    });
    if (res.status === 404) {
      return NextResponse.json({ error: 'attestation not found' }, { status: 404 });
    }
    if (!res.ok) {
      console.error('attestation/[id]: backend returned', res.status);
      return NextResponse.json({ error: 'Upstream service unavailable' }, { status: 502 });
    }
    raw = await res.json();
  } catch (e) {
    console.error('attestation/[id]: upstream request failed:', errorMessage(e));
    return NextResponse.json({ error: 'Upstream service unavailable' }, { status: 502 });
  }

  return NextResponse.json(
    {
      onchainId: Number(raw.onchain_id),
      result: Boolean(raw.result),
      timestamp: String(raw.timestamp),
      root: String(raw.root),
      prover: String(raw.prover),
      reserveSequence: Number(raw.reserve_sequence),
      ledgerId: raw.ledger_id ? String(raw.ledger_id) : null,
      mirroredAt: raw.mirrored_at ? String(raw.mirrored_at) : null,
    },
    { headers: { 'Cache-Control': CACHE_CONTROL } },
  );
}
