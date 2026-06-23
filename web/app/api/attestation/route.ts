import { NextResponse } from 'next/server';
import { fetchContractInfo, fetchLatestAttestation, type ContractInfo } from '@/lib/stellar';
import { attestationHistory, ledgerStats, mirrorAttestation, type LedgerStats } from '@/lib/db';
import { errorMessage } from '@/lib/errors';

// Reads the chain on every request; never cached.
export const runtime = 'nodejs';
export const dynamic = 'force-dynamic';

export async function GET() {
  let latestJson: {
    result: boolean;
    timestamp: string;
    root: string;
    prover: string;
    reserve_sequence: number;
  } | null = null;
  let info: ContractInfo | null = null;

  // The contract is the source of truth. A failure here is a real error state.
  // `info` (pinned verifier + image id, version, attestation count) is read
  // alongside the latest attestation so the UI reflects the full contract surface.
  try {
    const [latest, contractInfo] = await Promise.all([
      fetchLatestAttestation(),
      fetchContractInfo(),
    ]);
    info = contractInfo;
    if (latest) {
      latestJson = {
        result: latest.result,
        timestamp: latest.timestamp.toString(),
        root: latest.root.toString('hex'),
        prover: latest.prover,
        reserve_sequence: latest.reserve_sequence,
      };
    }
  } catch (e) {
    return NextResponse.json({ error: errorMessage(e) }, { status: 502 });
  }

  // Best-effort mirror + history. Neon is optional for the attestation view; if
  // it is not configured the view still renders from the chain read above.
  let history: Array<{
    result: boolean;
    timestamp: string;
    root: string;
    prover: string;
    reserve_sequence: string;
  }> = [];
  let dbAvailable = true;
  let stats: LedgerStats | null = null;
  try {
    if (latestJson) {
      await mirrorAttestation({
        result: latestJson.result,
        timestamp: latestJson.timestamp,
        root: latestJson.root,
        prover: latestJson.prover,
        reserve_sequence: String(latestJson.reserve_sequence),
      });
    }
    history = await attestationHistory();
    // The committed tree's real shape (set size, depth) — derived from the
    // generated ledger and the Merkle nodes. No balances or totals are read.
    stats = await ledgerStats();
  } catch {
    dbAvailable = false;
  }

  return NextResponse.json({ latest: latestJson, info, history, dbAvailable, stats });
}
