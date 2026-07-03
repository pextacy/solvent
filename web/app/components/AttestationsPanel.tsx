'use client';

import { Fragment, useEffect, useState } from 'react';
import {
  CopyButton,
  formatInstant,
  formatTimestamp,
  shortRoot,
  useSolventData,
  type View,
} from './shared';

type AttDetail = {
  onchainId: number;
  result: boolean;
  timestamp: string;
  root: string;
  prover: string;
  reserveSequence: number;
  ledgerId: string | null;
  mirroredAt: string | null;
};

// Loads one attestation by its on-chain id from the public single-attestation
// route. Backs the expandable history row: it shows the full (untruncated) root
// and prover, the bound reserve sequence, and — fields the summary table omits —
// the linked ledger id and when the row was mirrored into Neon.
function AttestationDetail({ id }: { id: number }) {
  type S =
    | { kind: 'loading' }
    | { kind: 'error'; message: string }
    | { kind: 'loaded'; data: AttDetail };
  const [state, setState] = useState<S>({ kind: 'loading' });

  useEffect(() => {
    let active = true;
    setState({ kind: 'loading' });
    (async () => {
      try {
        const res = await fetch(`/api/attestation/${id}`, { cache: 'no-store' });
        const json = await res.json();
        if (!active) return;
        if (!res.ok) {
          setState({ kind: 'error', message: json.error ?? `request failed (${res.status})` });
          return;
        }
        setState({ kind: 'loaded', data: json as AttDetail });
      } catch (e) {
        if (active) setState({ kind: 'error', message: e instanceof Error ? e.message : String(e) });
      }
    })();
    return () => {
      active = false;
    };
  }, [id]);

  if (state.kind === 'loading') return <div className="state">Reading attestation #{id}…</div>;
  if (state.kind === 'error')
    return <div className="error">Could not read attestation #{id}: {state.message}</div>;

  const d = state.data;
  return (
    <dl className="fields">
      <dt>Commitment root</dt>
      <dd>
        <div className="root-box">
          <code>{d.root}</code>
          <CopyButton value={d.root} />
        </div>
      </dd>
      <dt>Prover account</dt>
      <dd className="mono">{d.prover}</dd>
      <dt>Reserves read at</dt>
      <dd>Stellar ledger #{d.reserveSequence.toLocaleString('en-US')}</dd>
      {d.ledgerId && (
        <>
          <dt>Ledger</dt>
          <dd className="mono">{d.ledgerId}</dd>
        </>
      )}
      {d.mirroredAt && (
        <>
          <dt>Indexed</dt>
          <dd className="muted">
            {formatInstant(d.mirroredAt)}
            <span className="muted"> — mirrored from chain into Neon; the contract stays the source of truth</span>
          </dd>
        </>
      )}
    </dl>
  );
}

export default function AttestationsPanel() {
  const view: View = useSolventData();
  const [openId, setOpenId] = useState<number | null>(null);

  return (
    <>
      <section className="card" id="latest">
        <div className="card-head">
          <h2>Latest attestation</h2>
          {view.kind === 'loaded' && (
            <span className="badge-row">
              {view.data.health?.network && <span className="badge">{view.data.health.network}</span>}
              <span className={`badge ${view.data.dbAvailable ? 'ok' : 'warn'}`}>
                {view.data.dbAvailable ? '● Index live' : '○ Index offline'}
              </span>
              {view.data.latest && <span className="badge ok">● Live from chain</span>}
            </span>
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
            <div className="att-eyebrow">
              <span className="att-id">#{view.data.latest.onchainId}</span>
              <span className="label">On-chain attestation</span>
            </div>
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

              {view.data.latest.mirroredAt && (
                <>
                  <dt>Indexed</dt>
                  <dd className="muted">
                    {formatInstant(view.data.latest.mirroredAt)}
                    <span className="muted"> — mirrored from chain into Neon; the contract stays the source of truth</span>
                  </dd>
                </>
              )}
            </dl>
          </>
        )}
      </section>

      <section className="card" id="history">
        <div className="card-head">
          <h2>Attestation history</h2>
          {view.kind === 'loaded' && view.data.dbAvailable && view.data.history.length > 0 && (
            <span className="label">{view.data.history.length} on record · newest first</span>
          )}
        </div>
        <p className="muted lede">
          Every solvency proof ever written for this custodian, mirrored from the chain into Neon.
          The contract remains the source of truth — expand any row to re-read it on-chain.
        </p>

        {view.kind === 'loading' && <div className="state">Loading the attestation history…</div>}

        {view.kind === 'loaded' && !view.data.dbAvailable && (
          <div className="note">
            <strong>Mirror offline.</strong> The Neon attestation history is unavailable right now,
            so only the live chain read above is shown. The contract is the source of truth —
            nothing here depends on the database.
          </div>
        )}

        {view.kind === 'loaded' && view.data.dbAvailable && view.data.history.length === 0 && (
          <div className="state">No attestations recorded yet.</div>
        )}

        {view.kind === 'loaded' && view.data.dbAvailable && view.data.history.length > 0 && (
          <table className="history">
            <thead>
              <tr>
                <th>#</th>
                <th>Status</th>
                <th>Timestamp</th>
                <th>Root</th>
                <th>Prover</th>
                <th>Res. seq.</th>
                <th />
              </tr>
            </thead>
            <tbody>
              {view.data.history.map((row) => (
                <Fragment key={row.onchainId}>
                  <tr>
                    <td className="att-num">#{row.onchainId}</td>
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
                    <td style={{ textAlign: 'right' }}>
                      <button
                        type="button"
                        className="btn"
                        onClick={() => setOpenId(openId === row.onchainId ? null : row.onchainId)}
                      >
                        {openId === row.onchainId ? 'Hide' : 'Details'}
                      </button>
                    </td>
                  </tr>
                  {openId === row.onchainId && (
                    <tr>
                      <td colSpan={7}>
                        <AttestationDetail id={row.onchainId} />
                      </td>
                    </tr>
                  )}
                </Fragment>
              ))}
            </tbody>
          </table>
        )}
      </section>

      {view.kind === 'loaded' && view.data.info && (
        <section className="card" id="integrity">
          <h2>Contract integrity</h2>
          <p className="muted lede">
            What makes an attestation trustworthy: the contract pins the RISC Zero verifier and the
            guest program&apos;s image id at deployment, so only a real proof from this exact program,
            checked by this exact verifier, can ever be stored. These are pinned values, read live.
          </p>
          <dl className="fields">
            <dt>Contract</dt>
            <dd className="mono">
              {view.data.info.network ? (
                <a
                  href={`https://stellar.expert/explorer/${view.data.info.network}/contract/${view.data.info.contractId}`}
                  target="_blank"
                  rel="noreferrer"
                >
                  {view.data.info.contractId}
                </a>
              ) : (
                view.data.info.contractId
              )}
            </dd>

            <dt>Pinned verifier</dt>
            <dd className="mono">
              {view.data.info.network ? (
                <a
                  href={`https://stellar.expert/explorer/${view.data.info.network}/contract/${view.data.info.verifier}`}
                  target="_blank"
                  rel="noreferrer"
                >
                  {view.data.info.verifier}
                </a>
              ) : (
                view.data.info.verifier
              )}
            </dd>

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
    </>
  );
}
