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
    <section className="card">
      <h2>Inclusion check</h2>
      <p className="muted" style={{ fontSize: 13, marginTop: 0 }}>
        Enter your identifier and balance. The contract recomputes your Merkle path against the
        attested root on-chain and returns the verdict.
      </p>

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

      {view.kind === 'error' && (
        <div className="result-box bad" style={{ marginTop: 16 }}>
          Could not complete the check: {view.message}
        </div>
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
              <strong>Included.</strong> The contract confirmed this balance is in the proven set
              under the attested root.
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
    </section>
  );
}
