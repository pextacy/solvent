import { NextResponse } from 'next/server';
import { backendUrl, custodianBase } from '@/lib/config';
import { errorMessage } from '@/lib/errors';
import { clientIp, rateLimit, ATTESTATION_LIMIT } from '@/lib/ratelimit';

// Short shared-cache window to blunt repeated loads while keeping the view
// reasonably fresh; serve slightly-stale data while revalidating in the
// background. Applied only to successful reads, never to error responses.
const CACHE_CONTROL = 's-maxage=10, stale-while-revalidate=30';

// Thin proxy to the Solvent backend. The backend is the single integration
// point: it reads the contract (the source of truth), mirrors attestations into
// Neon, and serves coverage and reserves. This route reshapes the backend's
// responses into the payload the view consumes — it holds no database or
// contract access itself.
export const runtime = 'nodejs';
export const dynamic = 'force-dynamic';

type Json = Record<string, unknown>;

function asArray(v: unknown): Json[] {
  return Array.isArray(v) ? (v as Json[]) : [];
}

export async function GET(req: Request) {
  if (!rateLimit(`attestation:${clientIp(req)}`, ATTESTATION_LIMIT)) {
    return NextResponse.json({ error: 'too many requests' }, { status: 429 });
  }

  let latestRaw: Json | null;
  let contractRaw: Json | null = null;
  let historyRaw: unknown = [];
  let coverageRaw: Json | null = null;
  let reserveHistoryRaw: unknown = [];
  let healthRaw: Json | null = null;

  // `latest` is load-bearing — a failure here is a real error state. The
  // contract config, history, reserve coverage, reserve history, and health all
  // enrich the view; if any is momentarily unavailable the page still renders
  // from the latest read. `custodianBase()` is read inside the try so a missing
  // env var surfaces as a real error state in the UI rather than a 500.
  try {
    const base = custodianBase();
    // Bound the whole batch so a hung backend connection cannot hold this request
    // (and a server worker) open indefinitely. Above the backend's slow paths
    // (the `stellar` CLI fallback in /attestations/latest and /contract is ~45s).
    const signal = AbortSignal.timeout(60_000);
    const [latestRes, contractRes, historyRes, coverageRes, reserveHistRes, healthRes] =
      await Promise.all([
        fetch(`${base}/attestations/latest`, { cache: 'no-store', signal }),
        fetch(`${base}/contract`, { cache: 'no-store', signal }),
        fetch(`${base}/attestations?limit=25`, { cache: 'no-store', signal }),
        fetch(`${base}/coverage`, { cache: 'no-store', signal }),
        fetch(`${base}/reserves/history?limit=30`, { cache: 'no-store', signal }),
        fetch(`${backendUrl()}/health/ready`, { cache: 'no-store', signal }),
      ]);

    if (!latestRes.ok) {
      console.error('attestation: backend /attestations/latest returned', latestRes.status);
      return NextResponse.json({ error: 'Upstream service unavailable' }, { status: 502 });
    }
    latestRaw = await latestRes.json();
    if (contractRes.ok) contractRaw = await contractRes.json();
    if (historyRes.ok) historyRaw = await historyRes.json();
    if (coverageRes.ok) coverageRaw = await coverageRes.json();
    if (reserveHistRes.ok) reserveHistoryRaw = await reserveHistRes.json();
    if (healthRes.ok) healthRaw = await healthRes.json();
  } catch (e) {
    // Log the detail server-side; the raw message can leak the backend host.
    console.error('attestation: upstream request failed:', errorMessage(e));
    return NextResponse.json({ error: 'Upstream service unavailable' }, { status: 502 });
  }

  const latest = latestRaw
    ? {
        onchainId: Number(latestRaw.onchain_id),
        result: Boolean(latestRaw.result),
        timestamp: String(latestRaw.timestamp),
        root: String(latestRaw.root),
        prover: String(latestRaw.prover),
        reserve_sequence: Number(latestRaw.reserve_sequence),
        mirroredAt: latestRaw.mirrored_at ? String(latestRaw.mirrored_at) : null,
      }
    : null;

  const history = asArray(historyRaw).map((r) => ({
    onchainId: Number(r.onchain_id),
    result: Boolean(r.result),
    timestamp: String(r.timestamp),
    root: String(r.root),
    prover: String(r.prover),
    reserve_sequence: String(r.reserve_sequence),
  }));

  const info = contractRaw
    ? {
        contractId: String(contractRaw.contractId),
        network: contractRaw.network ? String(contractRaw.network) : null,
        admin: String(contractRaw.admin),
        verifier: String(contractRaw.verifier),
        imageId: String(contractRaw.imageId),
        paused: Boolean(contractRaw.paused),
        version: Number(contractRaw.version),
        count: Number(contractRaw.count),
      }
    : null;

  // Live reserve coverage from the backend's snapshot, paired with the proof.
  // `per_account` is the real per-account breakdown read from Stellar.
  const cov = (coverageRaw?.reserves ?? null) as Json | null;
  const reserves = cov
    ? {
        sequence: Number(cov.sequence),
        totalStroops: String(cov.total_stroops),
        takenAt: cov.taken_at ? String(cov.taken_at) : null,
        perAccount: asArray(cov.per_account).map((a) => ({
          account: String(a.account),
          stroops: String(a.stroops),
        })),
        perAsset: asArray(cov.per_asset).map((a) => ({
          asset: String(a.asset),
          amount: String(a.amount),
        })),
      }
    : null;

  // Reserve snapshot history — how the backing has moved over time.
  const reserveHistory = asArray(reserveHistoryRaw).map((s) => ({
    sequence: Number(s.sequence),
    totalStroops: String(s.total_stroops),
    takenAt: s.taken_at ? String(s.taken_at) : null,
  }));

  // Real backend/database health, read from /health/ready. When the readiness
  // probe is unreachable we fall back to inferring DB availability from whether
  // any mirrored history came back, so the view still shows an honest state.
  const health = healthRaw
    ? {
        ready: Boolean(healthRaw.ready),
        database: Boolean(healthRaw.database),
        network: healthRaw.network ? String(healthRaw.network) : null,
      }
    : null;
  const dbAvailable = health ? health.database : history.length > 0;

  return NextResponse.json(
    { latest, info, history, reserves, reserveHistory, health, dbAvailable },
    { headers: { 'Cache-Control': CACHE_CONTROL } },
  );
}
