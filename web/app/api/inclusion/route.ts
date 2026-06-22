import { NextResponse } from 'next/server';
import { checkInclusion, fetchLatestAttestation } from '@/lib/stellar';
import { findLedgerEntry } from '@/lib/db';
import { assemblePath } from '@/lib/inclusion';
import { errorMessage } from '@/lib/errors';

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
  const balance = BigInt(balanceStr);

  try {
    // No attestation yet — a real empty state, not an "excluded" result.
    const latest = await fetchLatestAttestation();
    if (!latest) {
      return NextResponse.json({
        status: 'no_attestation',
        included: false,
      });
    }

    // Identifier not in the generated, committed ledger — there is no leaf to
    // prove. A real negative result, determined before touching the chain.
    const entry = await findLedgerEntry(customerId);
    if (!entry) {
      return NextResponse.json({ status: 'not_in_ledger', included: false });
    }

    const leafIndex = Number(entry.leaf_index);
    const path = await assemblePath(leafIndex);
    // The contract recomputes the path against the attested root and returns the
    // verdict. We pass the balance the customer entered, so a wrong balance
    // yields a real on-chain `false`.
    const included = await checkInclusion(BigInt(leafIndex), balance, path);

    return NextResponse.json({
      status: 'checked',
      included,
      leafIndex,
      checkedBalance: balanceStr,
      // The customer's own stored balance from the GENERATED ledger, shown only
      // to explain a mismatch. Other customers' balances are never returned.
      ledgerBalance: String(entry.balance),
      root: latest.root.toString('hex'),
    });
  } catch (e) {
    return NextResponse.json({ error: errorMessage(e) }, { status: 502 });
  }
}
