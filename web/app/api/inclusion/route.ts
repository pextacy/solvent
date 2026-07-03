import { NextResponse } from 'next/server';
import { custodianBase } from '@/lib/config';
import { errorMessage } from '@/lib/errors';
import { clientIp, rateLimit, INCLUSION_LIMIT } from '@/lib/ratelimit';

// Mirror the backend's customer_id rule exactly (see backend/src/api/dto.rs:
// MAX_CUSTOMER_ID_LEN = 128, non-empty, no control characters). A tighter web
// rule than the backend's is a correctness bug, not extra safety: an operator can
// legitimately commit ids the backend accepts (e.g. `alice@example.com`, or ids up
// to 128 chars), and rejecting them here would lock those real, included customers
// out of the inclusion check entirely. The backend stays authoritative; this is
// only a neutral bound. Control chars are excluded because they would corrupt the
// prover's CSV, which the backend also rejects.
const MAX_CUSTOMER_ID_LEN = 128;
// eslint-disable-next-line no-control-regex
const CONTROL_CHAR_RE = /[\u0000-\u001f\u007f]/;

function customerIdError(id: string): string | null {
  if (id.length < 1 || id.length > MAX_CUSTOMER_ID_LEN) {
    return `customerId must be 1-${MAX_CUSTOMER_ID_LEN} characters`;
  }
  if (CONTROL_CHAR_RE.test(id)) {
    return 'customerId must not contain control characters';
  }
  return null;
}

// Thin proxy to the backend's inclusion check. The backend assembles the Merkle
// path from the committed ledger and asks the contract for the authoritative
// on-chain verdict (`onchain: true`) — the chain decides, not this server.
export const runtime = 'nodejs';
export const dynamic = 'force-dynamic';

export async function POST(req: Request) {
  if (!rateLimit(`inclusion:${clientIp(req)}`, INCLUSION_LIMIT)) {
    return NextResponse.json({ error: 'too many requests' }, { status: 429 });
  }

  let body: { customerId?: unknown; balance?: unknown };
  try {
    body = await req.json();
  } catch {
    return NextResponse.json({ error: 'invalid JSON body' }, { status: 400 });
  }

  const customerId = String(body.customerId ?? '').trim();
  const balanceStr = String(body.balance ?? '').trim();
  const idError = customerIdError(customerId);
  if (idError) {
    return NextResponse.json({ error: idError }, { status: 400 });
  }
  if (!/^\d+$/.test(balanceStr)) {
    return NextResponse.json(
      { error: 'balance must be a non-negative integer' },
      { status: 400 },
    );
  }

  try {
    const res = await fetch(`${custodianBase()}/inclusion`, {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      cache: 'no-store',
      // On-chain verification shells out to the `stellar` CLI on the backend (~45s
      // cap), so allow headroom above that but still bound a hung connection.
      signal: AbortSignal.timeout(60_000),
      body: JSON.stringify({ customer_id: customerId, balance: balanceStr, onchain: true }),
    });
    const json = await res.json().catch(() => ({}));
    if (!res.ok) {
      return NextResponse.json(
        { error: (json as { error?: string }).error ?? `request failed (${res.status})` },
        { status: 502 },
      );
    }

    // No attestation / not in the committed ledger are real negative states.
    if (json.status !== 'checked') {
      return NextResponse.json({ status: json.status, included: false });
    }

    // The on-chain re-verification is authoritative when it ran.
    const included =
      typeof json.onchain_included === 'boolean' ? json.onchain_included : Boolean(json.included);

    return NextResponse.json({
      status: 'checked',
      included,
      leafIndex: Number(json.leaf_index),
      checkedBalance: String(json.checked_balance),
      ledgerBalance: String(json.ledger_balance),
      root: String(json.root),
      // The self-contained, independently-verifiable proof receipt assembled by the
      // backend. Passed through verbatim so the client can offer it for download;
      // the customer re-checks it on-chain without trusting this server.
      receipt: json.receipt ?? null,
    });
  } catch (e) {
    // Log the detail server-side (the raw message can leak the backend host on
    // ECONNREFUSED); return a generic message to the client.
    console.error('inclusion: upstream request failed:', errorMessage(e));
    return NextResponse.json({ error: 'Upstream service unavailable' }, { status: 502 });
  }
}
