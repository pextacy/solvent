'use client';

import { useEffect, useState } from 'react';
import { formatXlm } from './shared';

// "Audit the reserves yourself." R is host-attested, not proven in-circuit — but
// the attestation binds the ledger sequence the reserves were read at, so anyone
// can re-read the same accounts and reproduce the figure. This panel hands over
// exactly what's needed to do that: each reserve account, a direct Horizon link to
// re-read it, a Stellar Expert link to inspect it, and the bound reserve sequence.
// The verdict comes from the chain, not from this server.

type Account = {
  account: string;
  label: string | null;
  balanceStroops: string | null;
  horizonUrl: string;
  controlVerifiedAt: string | null;
  controlSequence: number | null;
};

type Audit = {
  reserveSequence: number | null;
  attestationId: number | null;
  network: string;
  horizonBase: string;
  snapshotSequence: number | null;
  totalStroops: string | null;
  accounts: Account[];
};

type View =
  | { kind: 'loading' }
  | { kind: 'error'; message: string }
  | { kind: 'data'; audit: Audit };

function shortKey(k: string): string {
  return k.length > 12 ? `${k.slice(0, 6)}…${k.slice(-6)}` : k;
}

function expertUrl(network: string, account: string): string {
  // Stellar Expert covers public and testnet; map the network name straight in.
  return `https://stellar.expert/explorer/${encodeURIComponent(network)}/account/${account}`;
}

export default function ReserveAudit() {
  const [view, setView] = useState<View>({ kind: 'loading' });

  useEffect(() => {
    let alive = true;
    (async () => {
      try {
        const res = await fetch('/api/reserves-audit', { cache: 'no-store' });
        const json = await res.json();
        if (!alive) return;
        if (!res.ok) {
          setView({ kind: 'error', message: json.error ?? `request failed (${res.status})` });
          return;
        }
        setView({ kind: 'data', audit: json as Audit });
      } catch (e) {
        if (!alive) return;
        setView({ kind: 'error', message: e instanceof Error ? e.message : String(e) });
      }
    })();
    return () => {
      alive = false;
    };
  }, []);

  return (
    <section className="card" id="audit">
      <div className="card-head">
        <h2>Audit the reserves yourself</h2>
        <span className="label">Don’t trust — verify</span>
      </div>
      <p className="muted lede">
        The reserve total <span className="mono">R</span> is a host-attested input, not proven
        in-circuit — but the attestation binds the ledger sequence it was read at, so anyone can
        re-read the same accounts and reproduce the figure. Re-read each account below on Horizon;
        the chain is the source of truth, not this page.
      </p>

      {view.kind === 'loading' && (
        <div className="muted" style={{ padding: '8px 0' }}>
          Loading the reserve account set…
        </div>
      )}

      {view.kind === 'error' && (
        <div className="result-box bad">Could not load the reserve audit: {view.message}</div>
      )}

      {view.kind === 'data' && (
        <>
          <div style={{ marginBottom: 14 }}>
            <span className="label">Bound reserve sequence</span>{' '}
            <span className="mono">
              {view.audit.reserveSequence !== null
                ? `#${view.audit.reserveSequence.toLocaleString('en-US')}`
                : 'no attestation yet'}
            </span>
          </div>

          {view.audit.accounts.length === 0 ? (
            <div className="muted">No reserve accounts are configured for this custodian.</div>
          ) : (
            <table className="history">
              <thead>
                <tr>
                  <th>Reserve account</th>
                  <th style={{ textAlign: 'right' }}>Balance (XLM)</th>
                  <th style={{ textAlign: 'center' }}>Control proof</th>
                  <th style={{ textAlign: 'right' }}>Re-read it yourself</th>
                </tr>
              </thead>
              <tbody>
                {view.audit.accounts.map((a) => (
                  <tr key={a.account}>
                    <td className="mono" title={a.account}>
                      {shortKey(a.account)}
                      {a.label ? <span className="muted"> · {a.label}</span> : null}
                    </td>
                    <td className="mono" style={{ textAlign: 'right' }}>
                      {a.balanceStroops ? formatXlm(a.balanceStroops) : '—'}
                    </td>
                    <td
                      style={{ textAlign: 'center' }}
                      title={
                        a.controlVerifiedAt
                          ? `Key-control proof verified${
                              a.controlSequence ? ` at ledger #${a.controlSequence}` : ''
                            }`
                          : 'No key-control proof on file — balance observed only'
                      }
                    >
                      {a.controlVerifiedAt ? '✓ proven' : '—'}
                    </td>
                    <td style={{ textAlign: 'right' }}>
                      <a href={a.horizonUrl} target="_blank" rel="noreferrer">
                        Horizon
                      </a>
                      {' · '}
                      <a
                        href={expertUrl(view.audit.network, a.account)}
                        target="_blank"
                        rel="noreferrer"
                      >
                        Explorer
                      </a>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}

          {view.audit.totalStroops && (
            <div className="note" style={{ marginTop: 16 }}>
              <strong>Total snapshotted reserves:</strong> {formatXlm(view.audit.totalStroops)} XLM
              {view.audit.snapshotSequence !== null && (
                <>
                  {' '}
                  at ledger #{view.audit.snapshotSequence.toLocaleString('en-US')}
                </>
              )}
              . The figures above are a cached snapshot — the Horizon links read the live accounts,
              so you confirm the number rather than take it on trust.
            </div>
          )}
        </>
      )}
    </section>
  );
}
