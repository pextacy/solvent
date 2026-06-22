import { NextResponse } from 'next/server';
import { fetchLatestAttestation } from '@/lib/stellar';
import { attestationHistory, mirrorAttestation } from '@/lib/db';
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

  // The contract is the source of truth. A failure here is a real error state.
  try {
    const latest = await fetchLatestAttestation();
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
  } catch {
    dbAvailable = false;
  }

  return NextResponse.json({ latest: latestJson, history, dbAvailable });
}
