'use client';

import { useEffect, useState } from 'react';

type Attestation = {
  result: boolean;
  timestamp: string;
  root: string;
  prover: string;
  reserve_sequence: number;
};

type HistoryRow = {
  result: boolean;
  timestamp: string;
  root: string;
  prover: string;
  reserve_sequence: string;
};

type ContractInfo = {
  contractId: string;
  admin: string;
  verifier: string;
  imageId: string;
  paused: boolean;
  version: number;
  count: number;
};

type Reserves = {
  sequence: number;
  totalStroops: string;
  takenAt: string | null;
};

type Payload = {
  latest: Attestation | null;
  info: ContractInfo | null;
  history: HistoryRow[];
  dbAvailable: boolean;
  reserves: Reserves | null;
};

type View =
  | { kind: 'loading' }
  | { kind: 'error'; message: string }
  | { kind: 'loaded'; data: Payload };

function formatTimestamp(seconds: string): string {
  const n = Number(seconds);
  if (!Number.isFinite(n) || n <= 0) return `${seconds} (raw)`;
  return new Date(n * 1000).toISOString().replace('T', ' ').replace('.000Z', ' UTC');
}

function shortRoot(hex: string): string {
  return hex.length > 20 ? `${hex.slice(0, 10)}…${hex.slice(-8)}` : hex;
}

// 1 XLM = 10,000,000 stroops. Formats the raw stroop total to XLM without
// floating-point error, trimming trailing zeros in the fractional part.
function formatXlm(stroops: string): string {
  let n: bigint;
  try {
    n = BigInt(stroops);
  } catch {
    return `${stroops} stroops`;
  }
  const whole = n / 10_000_000n;
  const frac = (n % 10_000_000n).toString().padStart(7, '0').replace(/0+$/, '');
  return frac ? `${whole.toLocaleString('en-US')}.${frac}` : whole.toLocaleString('en-US');
}

function formatInstant(value: string): string {
  const d = new Date(value);
  if (Number.isNaN(d.getTime())) return value;
  return d.toISOString().replace('T', ' ').replace('.000Z', ' UTC').replace('Z', ' UTC');
}

function CopyButton({ value }: { value: string }) {
  const [copied, setCopied] = useState(false);
  return (
    <button
      type="button"
      className="copy-btn"
      onClick={async () => {
        try {
          await navigator.clipboard.writeText(value);
          setCopied(true);
          setTimeout(() => setCopied(false), 1200);
        } catch {
          /* clipboard unavailable; ignore */
        }
      }}
    >
      {copied ? 'Copied' : 'Copy'}
    </button>
  );
}

export default function AttestationView() {
  const [view, setView] = useState<View>({ kind: 'loading' });

  useEffect(() => {
    let active = true;
    (async () => {
      try {
        const res = await fetch('/api/attestation', { cache: 'no-store' });
        const json = await res.json();
        if (!active) return;
        if (!res.ok) {
          setView({ kind: 'error', message: json.error ?? `request failed (${res.status})` });
          return;
        }
        setView({ kind: 'loaded', data: json as Payload });
      } catch (e) {
        if (active) setView({ kind: 'error', message: e instanceof Error ? e.message : String(e) });
      }
    })();
    return () => {
      active = false;
    };
  }, []);

  return (
    <>
      <section className="card" id="history">
        <div className="card-head">
          <h2>Latest attestation</h2>
          {view.kind === 'loaded' && view.data.latest && (
            <span className="badge ok">● Live from chain</span>
          )}
        </div>
        <p className="muted lede">
          The most recent solvency proof written on-chain. Every field below is read live from the
          contract — the source of truth — not from a cache.
        </p>

        {view.kind === 'loading' && <div className="state">Reading the latest attestation…</div>}

        {view.kind === 'error' && (
          <div className="error">Could not read the contract: {view.message}</div>
        )}

        {view.kind === 'loaded' && !view.data.latest && (
          <div className="state">
            No attestation has been written yet. Once a proof is submitted on-chain, it appears here.
          </div>
        )}

        {view.kind === 'loaded' && view.data.latest && (
          <>
            <dl className="fields">
              <dt>Status</dt>
              <dd>
                {view.data.latest.result ? (
                  <span className="badge ok">✓ Solvent — reserves cover liabilities</span>
                ) : (
                  <span className="badge bad">✕ Insolvent</span>
                )}
              </dd>

              <dt>Timestamp</dt>
              <dd>{formatTimestamp(view.data.latest.timestamp)}</dd>

              <dt>Commitment root</dt>
              <dd>
                <div className="root-box">
                  <code>{view.data.latest.root}</code>
                  <CopyButton value={view.data.latest.root} />
                </div>
              </dd>

              <dt>Prover account</dt>
              <dd className="mono">{view.data.latest.prover}</dd>

              <dt>Reserves read at</dt>
              <dd>
                Stellar ledger #{view.data.latest.reserve_sequence}
                <span className="muted"> — the fixed sequence the reserve balances were bound at</span>
              </dd>
            </dl>

            {view.data.dbAvailable && view.data.history.length > 1 && (
              <>
                <div className="card-head" style={{ marginTop: 28 }}>
                  <h2>Attestation history</h2>
                  <span className="label">{view.data.history.length} on record · newest first</span>
                </div>
                <p className="muted" style={{ fontSize: 13, margin: '0 0 4px' }}>
                  Mirrored from the chain into Neon. The contract remains the source of truth.
                </p>
                <table className="history">
                  <thead>
                    <tr>
                      <th>Status</th>
                      <th>Timestamp</th>
                      <th>Root</th>
                      <th>Prover</th>
                      <th>Res. seq.</th>
                    </tr>
                  </thead>
                  <tbody>
                    {view.data.history.map((row) => (
                      <tr key={`${row.root}:${row.timestamp}`}>
                        <td>
                          {row.result ? (
                            <span className="badge ok">✓ Solvent</span>
                          ) : (
                            <span className="badge bad">✕ Insolvent</span>
                          )}
                        </td>
                        <td>{formatTimestamp(row.timestamp)}</td>
                        <td className="mono">{shortRoot(row.root)}</td>
                        <td className="mono">{shortRoot(row.prover)}</td>
                        <td>{row.reserve_sequence}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </>
            )}

            {!view.data.dbAvailable && (
              <div className="note" style={{ marginTop: 24 }}>
                <strong>Mirror offline.</strong> The Neon attestation history is unavailable right
                now, so only the live chain read above is shown. The contract is the source of
                truth — nothing here depends on the database.
              </div>
            )}
          </>
        )}
      </section>

      {view.kind === 'loaded' && view.data.info && (
        <section className="card">
          <h2>Contract integrity</h2>
          <p className="muted lede">
            What makes an attestation trustworthy: the contract pins the RISC Zero verifier and the
            guest program&apos;s image id at deployment, so only a real proof from this exact program,
            checked by this exact verifier, can ever be stored. These are pinned values, read live.
          </p>
          <dl className="fields">
            <dt>Contract</dt>
            <dd className="mono">{view.data.info.contractId}</dd>

            <dt>Pinned verifier</dt>
            <dd className="mono">{view.data.info.verifier}</dd>

            <dt>Pinned guest image id</dt>
            <dd className="mono">{view.data.info.imageId}</dd>

            <dt>Admin</dt>
            <dd className="mono">{view.data.info.admin}</dd>

            <dt>Attestations written</dt>
            <dd>{view.data.info.count}</dd>

            <dt>Submissions</dt>
            <dd>
              {view.data.info.paused ? (
                <span className="badge warn">Paused</span>
              ) : (
                <span className="badge ok">Open</span>
              )}
            </dd>

            <dt>Interface version</dt>
            <dd>v{view.data.info.version}</dd>
          </dl>
        </section>
      )}

      {view.kind === 'loaded' && view.data.reserves && (
        <section className="card">
          <div className="card-head">
            <h2>Live reserves</h2>
            <span className="label">Bound at a fixed sequence</span>
          </div>
          <p className="muted lede">
            The reserve side of the proof, read live from real Stellar testnet accounts at a fixed
            ledger sequence — never an asserted number. The proof shows that these reserves cover the
            total liability; the liability itself stays private.
          </p>
          <div className="stat-grid">
            <div className="stat">
              <div className="stat-value">{formatXlm(view.data.reserves.totalStroops)}</div>
              <div className="stat-label">Total reserves (XLM)</div>
            </div>
            <div className="stat">
              <div className="stat-value">#{view.data.reserves.sequence.toLocaleString('en-US')}</div>
              <div className="stat-label">Ledger sequence</div>
            </div>
            {view.data.reserves.takenAt && (
              <div className="stat">
                <div className="stat-value" style={{ fontSize: 16 }}>
                  {formatInstant(view.data.reserves.takenAt)}
                </div>
                <div className="stat-label">Snapshot taken</div>
              </div>
            )}
          </div>
        </section>
      )}
    </>
  );
}
