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

type Payload = {
  latest: Attestation | null;
  history: HistoryRow[];
  dbAvailable: boolean;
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
    <section className="card">
      <h2>Latest attestation</h2>
      {view.kind === 'loading' && <div className="state">Reading the contract…</div>}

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
                <span className="badge ok">Solvent — reserves cover liabilities</span>
              ) : (
                <span className="badge bad">Insolvent</span>
              )}
            </dd>

            <dt>Timestamp</dt>
            <dd>{formatTimestamp(view.data.latest.timestamp)}</dd>

            <dt>Commitment root</dt>
            <dd className="mono">{view.data.latest.root}</dd>

            <dt>Prover account</dt>
            <dd className="mono">{view.data.latest.prover}</dd>

            <dt>Reserve ledger seq.</dt>
            <dd>{view.data.latest.reserve_sequence}</dd>
          </dl>

          {view.data.dbAvailable && view.data.history.length > 1 && (
            <>
              <h2 style={{ marginTop: 24 }}>Attestation history</h2>
              <p className="muted" style={{ fontSize: 13, margin: '0 0 4px' }}>
                Mirrored from the chain into Neon. Newest first.
              </p>
              <table className="history">
                <thead>
                  <tr>
                    <th>Status</th>
                    <th>Timestamp</th>
                    <th>Root</th>
                    <th>Res. seq.</th>
                  </tr>
                </thead>
                <tbody>
                  {view.data.history.map((row) => (
                    <tr key={`${row.root}:${row.timestamp}`}>
                      <td>{row.result ? 'Solvent' : 'Insolvent'}</td>
                      <td>{formatTimestamp(row.timestamp)}</td>
                      <td className="mono">{shortRoot(row.root)}</td>
                      <td>{row.reserve_sequence}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </>
          )}
        </>
      )}
    </section>
  );
}
