import { NextResponse } from 'next/server';
import { custodianBase } from '@/lib/config';
import { errorMessage } from '@/lib/errors';

// Thin proxy to the Solvent backend. The backend is the single integration
// point: it reads the contract (the source of truth), mirrors attestations into
// Neon, and serves coverage. This route reshapes the backend's responses into
// the payload the view consumes — it holds no database or contract access itself.
export const runtime = 'nodejs';
export const dynamic = 'force-dynamic';

export async function GET() {
  let latestRaw: Record<string, unknown> | null;
  let contractRaw: Record<string, unknown> | null = null;
  let historyRaw: unknown = [];
  let coverageRaw: Record<string, unknown> | null = null;

  // `latest` is load-bearing — a failure here is a real error state. The
  // contract config, history, and reserve coverage enrich the view; if any is
  // momentarily unavailable the page still renders from the latest read.
  // `custodianBase()` is read inside the try so a missing env var surfaces as a
  // real error state in the UI rather than crashing the handler with a 500.
  try {
    const base = custodianBase();
    const [latestRes, contractRes, historyRes, coverageRes] = await Promise.all([
      fetch(`${base}/attestations/latest`, { cache: 'no-store' }),
      fetch(`${base}/contract`, { cache: 'no-store' }),
      fetch(`${base}/attestations?limit=25`, { cache: 'no-store' }),
      fetch(`${base}/coverage`, { cache: 'no-store' }),
    ]);

    if (!latestRes.ok) {
      const body = await latestRes.json().catch(() => ({}));
      return NextResponse.json(
        { error: (body as { error?: string }).error ?? `backend returned ${latestRes.status}` },
        { status: 502 },
      );
    }
    latestRaw = await latestRes.json();
    if (contractRes.ok) contractRaw = await contractRes.json();
    if (historyRes.ok) historyRaw = await historyRes.json();
    if (coverageRes.ok) coverageRaw = await coverageRes.json();
  } catch (e) {
    return NextResponse.json({ error: errorMessage(e) }, { status: 502 });
  }

  const latest = latestRaw
    ? {
        result: Boolean(latestRaw.result),
        timestamp: String(latestRaw.timestamp),
        root: String(latestRaw.root),
        prover: String(latestRaw.prover),
        reserve_sequence: Number(latestRaw.reserve_sequence),
      }
    : null;

  const history = Array.isArray(historyRaw)
    ? historyRaw.map((r: Record<string, unknown>) => ({
        result: Boolean(r.result),
        timestamp: String(r.timestamp),
        root: String(r.root),
        prover: String(r.prover),
        reserve_sequence: String(r.reserve_sequence),
      }))
    : [];

  const info = contractRaw
    ? {
        contractId: String(contractRaw.contractId),
        admin: String(contractRaw.admin),
        verifier: String(contractRaw.verifier),
        imageId: String(contractRaw.imageId),
        paused: Boolean(contractRaw.paused),
        version: Number(contractRaw.version),
        count: Number(contractRaw.count),
      }
    : null;

  // Live reserve coverage from the backend's snapshot, paired with the proof.
  const cov = (coverageRaw?.reserves ?? null) as Record<string, unknown> | null;
  const reserves = cov
    ? {
        sequence: Number(cov.sequence),
        totalStroops: String(cov.total_stroops),
        takenAt: cov.taken_at ? String(cov.taken_at) : null,
      }
    : null;

  return NextResponse.json({ latest, info, history, reserves, dbAvailable: true, stats: null });
}
