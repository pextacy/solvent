'use client';

import { formatInstant, formatTimestamp, formatXlm, useSolventData, type View } from './shared';

// The overview's focal card: solvency at a glance. It pairs the proven result
// (the attestation — the authority for solvency) with the live reserve backing,
// then points to the dedicated pages for the full detail. Everything here is
// read from the backend aggregate; nothing is asserted.
export default function CoverageSummary() {
  const view: View = useSolventData();

  return (
    <section className="card" id="coverage">
      <div className="card-head">
        <h2>Solvency at a glance</h2>
        {view.kind === 'loaded' && (
          <span className="badge-row">
            {view.data.health?.network && <span className="badge">{view.data.health.network}</span>}
            <span className={`badge ${view.data.dbAvailable ? 'ok' : 'warn'}`}>
              {view.data.dbAvailable ? '● Index live' : '○ Index offline'}
            </span>
          </span>
        )}
      </div>
      <p className="muted lede">
        The proven solvency result, paired with the live reserve backing it was bound to. The proof
        is the authority for solvency; the reserves are the live figure anyone can re-read on-chain.
      </p>

      {view.kind === 'loading' && <div className="state">Reading the latest proof and reserves…</div>}

      {view.kind === 'error' && (
        <div className="error">Could not reach the backend: {view.message}</div>
      )}

      {view.kind === 'loaded' && (
        <>
          <div className={`verdict ${view.data.latest?.result ? 'ok' : view.data.latest ? 'bad' : 'idle'}`}>
            {view.data.latest ? (
              view.data.latest.result ? (
                <>
                  <span className="verdict-mark" aria-hidden>✓</span>
                  <div>
                    <strong>Solvent</strong>
                    <span className="muted"> — reserves cover every customer balance (R ≥ L), proven in zero knowledge.</span>
                  </div>
                </>
              ) : (
                <>
                  <span className="verdict-mark" aria-hidden>✕</span>
                  <div>
                    <strong>Insolvent</strong>
                    <span className="muted"> — the latest proof did not establish that reserves cover liabilities.</span>
                  </div>
                </>
              )
            ) : (
              <div>
                <strong>No attestation yet</strong>
                <span className="muted"> — once a proof is written on-chain, the verdict appears here.</span>
              </div>
            )}
          </div>

          <div className="stat-grid" style={{ marginTop: 20 }}>
            {view.data.reserves && (
              <div className="stat">
                <div className="stat-value">{formatXlm(view.data.reserves.totalStroops)}</div>
                <div className="stat-label">Total reserves (XLM)</div>
              </div>
            )}
            {view.data.latest && (
              <div className="stat">
                <div className="stat-value">#{view.data.latest.onchainId}</div>
                <div className="stat-label">Latest attestation</div>
              </div>
            )}
            {view.data.info && (
              <div className="stat">
                <div className="stat-value">{view.data.info.count}</div>
                <div className="stat-label">Proofs written</div>
              </div>
            )}
            {view.data.latest && (
              <div className="stat">
                <div className="stat-value">#{view.data.latest.reserve_sequence.toLocaleString('en-US')}</div>
                <div className="stat-label">Reserve ledger seq.</div>
              </div>
            )}
          </div>

          {view.data.latest && (
            <p className="muted" style={{ fontSize: 13, marginTop: 14 }}>
              Last proof written {formatTimestamp(view.data.latest.timestamp)}
              {view.data.reserves?.takenAt
                ? ` · reserves snapshot ${formatInstant(view.data.reserves.takenAt)}`
                : ''}
              .
            </p>
          )}

          <div className="link-grid">
            <a className="link-card" href="/attestations">
              <h3>Attestations →</h3>
              <p>The full history of solvency proofs, each re-readable on-chain, plus contract integrity.</p>
            </a>
            <a className="link-card" href="/reserves">
              <h3>Reserves →</h3>
              <p>Live reserve total, the per-account breakdown, and how the backing has moved over time.</p>
            </a>
            <a className="link-card" href="/verify">
              <h3>Verify inclusion →</h3>
              <p>Check that a specific balance is in the proven set, recomputed against the attested root.</p>
            </a>
          </div>
        </>
      )}
    </section>
  );
}
