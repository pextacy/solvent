'use client';

import { FormEvent, useState } from 'react';

type Result =
  | { status: 'checked'; included: boolean; leafIndex: number; checkedBalance: string; ledgerBalance: string; root: string }
  | { status: 'no_attestation'; included: false }
  | { status: 'not_in_ledger'; included: false };

type View =
  | { kind: 'idle' }
  | { kind: 'loading' }
  | { kind: 'error'; message: string }
  | { kind: 'result'; data: Result };

export default function InclusionCheck() {
  const [customerId, setCustomerId] = useState('');
  const [balance, setBalance] = useState('');
  const [view, setView] = useState<View>({ kind: 'idle' });

  async function onSubmit(e: FormEvent) {
    e.preventDefault();
    setView({ kind: 'loading' });
    try {
      const res = await fetch('/api/inclusion', {
        method: 'POST',
        headers: { 'content-type': 'application/json' },
        body: JSON.stringify({ customerId: customerId.trim(), balance: balance.trim() }),
      });
      const json = await res.json();
      if (!res.ok) {
        setView({ kind: 'error', message: json.error ?? `request failed (${res.status})` });
        return;
      }
      setView({ kind: 'result', data: json as Result });
    } catch (err) {
      setView({ kind: 'error', message: err instanceof Error ? err.message : String(err) });
    }
  }

  return (
    <section className="card" id="inclusion">
      <div className="card-head">
        <h2>Verify your inclusion</h2>
        <span className="label">On-chain check</span>
      </div>
      <p className="muted lede">
        Enter your identifier and balance. The contract recomputes your Merkle path against the
        attested root on-chain and returns the verdict — the chain decides, not this page.
      </p>

      <div className="split">
        <div>
          <form className="inclusion" onSubmit={onSubmit}>
            <label className="field">
              Customer identifier
              <input
                className="text"
                type="text"
                value={customerId}
                onChange={(e) => setCustomerId(e.target.value)}
                placeholder="cust-00000000"
                autoComplete="off"
              />
            </label>
            <label className="field">
              Balance
              <input
                className="text"
                type="text"
                inputMode="numeric"
                value={balance}
                onChange={(e) => setBalance(e.target.value)}
                placeholder="non-negative integer"
                autoComplete="off"
              />
            </label>
            <button className="primary" type="submit" disabled={view.kind === 'loading'}>
              {view.kind === 'loading' ? 'Checking on-chain…' : 'Check inclusion'}
            </button>
          </form>

          {view.kind === 'idle' && (
            <div className="awaiting">
              <div className="ring">
                <span aria-hidden />
              </div>
              <h3>Awaiting parameters</h3>
              <p>
                Enter an identifier and balance above to recompute the Merkle path against the
                attested root on-chain.
              </p>
            </div>
          )}

          {view.kind === 'error' && (
            <div className="result-box bad">Could not complete the check: {view.message}</div>
          )}

          {view.kind === 'result' && view.data.status === 'no_attestation' && (
            <div className="result-box warn">
              No attestation has been written yet, so there is nothing to check against.
            </div>
          )}

          {view.kind === 'result' && view.data.status === 'not_in_ledger' && (
            <div className="result-box bad">
              <strong>Not included.</strong> This identifier is not in the committed ledger.
            </div>
          )}

          {view.kind === 'result' && view.data.status === 'checked' && (
            <div className={`result-box ${view.data.included ? 'ok' : 'bad'}`}>
              {view.data.included ? (
                <>
                  <strong>Included.</strong> The contract confirmed this balance is in the proven
                  set under the attested root.
                </>
              ) : (
                <>
                  <strong>Not included.</strong> The contract did not resolve this identifier and
                  balance to the attested root.
                  {view.data.checkedBalance !== view.data.ledgerBalance && (
                    <div className="muted" style={{ marginTop: 8, fontSize: 13 }}>
                      The generated ledger records balance {view.data.ledgerBalance} for this
                      identifier; you entered {view.data.checkedBalance}.
                    </div>
                  )}
                </>
              )}
              <div className="mono" style={{ marginTop: 10, fontSize: 12 }}>
                leaf #{view.data.leafIndex} · root {view.data.root.slice(0, 10)}…
              </div>
            </div>
          )}
        </div>

        <aside className="side">
          <div className="label">
            <span className="net-dot" aria-hidden />
            How this check works
          </div>
          <div className="item">
            <h4>On-chain recomputation</h4>
            <p>
              The contract rebuilds your Merkle path and compares it to the attested root it stores.
              The verdict comes from the chain, the source of truth — not from this server.
            </p>
          </div>
          <div className="item">
            <h4>Merkle-sum commitment</h4>
            <p>
              Your identifier and balance hash to a leaf with Poseidon2; the path proves that leaf
              sits under the published root that binds the entire proven set.
            </p>
          </div>
          <div className="item">
            <h4>Generated ledger</h4>
            <p>
              Identifiers and balances come from a deterministic, seeded ledger — not real
              customers. The reserve side, contract, and proofs are real on Stellar testnet.
            </p>
          </div>
        </aside>
      </div>
    </section>
  );
}
