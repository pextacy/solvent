import { NextResponse } from 'next/server';
import { custodianBase } from '@/lib/config';
import { errorMessage } from '@/lib/errors';

// Thin proxy to the backend's inclusion check. The backend assembles the Merkle
// path from the committed ledger and asks the contract for the authoritative
// on-chain verdict (`onchain: true`) — the chain decides, not this server.
export const runtime = 'nodejs';
export const dynamic = 'force-dynamic';

export async function POST(req: Request) {
  let body: { customerId?: unknown; balance?: unknown };
  try {
    body = await req.json();
  } catch {
    return NextResponse.json({ error: 'invalid JSON body' }, { status: 400 });
  }

  const customerId = String(body.customerId ?? '').trim();
  const balanceStr = String(body.balance ?? '').trim();
  if (!customerId) {
    return NextResponse.json({ error: 'customerId is required' }, { status: 400 });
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
    });
  } catch (e) {
    return NextResponse.json({ error: errorMessage(e) }, { status: 502 });
  }
}
