'use client';

import { FormEvent, useState } from 'react';
import { verifyInclusion, type PathStep, type InclusionResult } from '@/lib/poseidon2';

// Map the receipt's contract-shaped path (`{ sibling_hash, sibling_sum,
// current_is_left }`) to the verifier's PathStep. Returns null on any shape
// surprise so local verification simply doesn't claim a result.
function toPath(raw: unknown): PathStep[] | null {
  if (!Array.isArray(raw)) return null;
  const out: PathStep[] = [];
  for (const s of raw) {
    if (!s || typeof s !== 'object') return null;
    const o = s as Record<string, unknown>;
    out.push({
      siblingHash: String(o.sibling_hash),
      siblingSum: String(o.sibling_sum),
      currentIsLeft: Boolean(o.current_is_left),
    });
  }
  return out;
}

// Recompute the Merkle root entirely in the browser from the receipt, with the
// SAME Poseidon2 params the guest and contract use, and compare to the attested
// root. No network, no server trust. Returns null when there's no receipt/path.
function localVerify(receipt: Receipt | null): InclusionResult | null {
  if (!receipt || !receipt.root) return null;
  const path = toPath(receipt.path);
  if (!path) return null;
  try {
    return verifyInclusion(BigInt(receipt.leaf_index), BigInt(receipt.balance), path, receipt.root);
  } catch {
    return null;
  }
}

// A self-contained inclusion proof the customer can re-verify on-chain without
// trusting this server. Mirrors the backend's InclusionReceipt verbatim.
type Receipt = {
  customer_id: string;
  leaf_index: number;
  balance: string;
  root: string;
  attestation_id: number;
  reserve_sequence: number;
  attestation_timestamp: number;
  contract_id: string;
  network: string;
  path: unknown;
  onchain_verify_command: string;
};

type Result =
  | {
      status: 'checked';
      included: boolean;
      leafIndex: number;
      checkedBalance: string;
      ledgerBalance: string;
      root: string;
      receipt?: Receipt | null;
    }
  | { status: 'no_attestation'; included: false }
  | { status: 'not_in_ledger'; included: false };

// Download the receipt as a JSON file. Pure client-side: builds a Blob and clicks
// a transient anchor. The file carries the Merkle path, the attested root, and the
// exact `stellar` command to reproduce the verdict on-chain.
function downloadReceipt(receipt: Receipt) {
  const blob = new Blob([JSON.stringify(receipt, null, 2)], { type: 'application/json' });
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = `solvent-inclusion-${receipt.customer_id}-att${receipt.attestation_id}.json`;
  document.body.appendChild(a);
  a.click();
  a.remove();
  URL.revokeObjectURL(url);
}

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

  // Capture the receipt as a plain const here, where the discriminated union is
  // narrowed, so the download closure below keeps its type without re-narrowing a
  // property access inside a callback.
  const checkedReceipt =
    view.kind === 'result' && view.data.status === 'checked' ? view.data.receipt ?? null : null;
  // Independent, in-browser recomputation of the root from the receipt.
  const local = localVerify(checkedReceipt);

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
              {local && (
                <div
                  className="mono"
                  style={{
                    marginTop: 8,
                    fontSize: 12,
                    color: local.ok ? 'var(--ok, #1a7f4b)' : 'var(--muted)',
                  }}
                  title={
                    local.ok
                      ? 'The Merkle root was recomputed in your browser with the same Poseidon2 parameters the guest and Soroban contract use — and it matches the attested root. No trust in this server.'
                      : `In-browser recompute: ${local.reason}`
                  }
                >
                  {local.ok
                    ? '✓ Verified locally in your browser — recomputed the root, no server trust'
                    : `⚠ In-browser recompute did not match: ${local.reason}`}
                </div>
              )}
              {checkedReceipt && (
                <div className="btn-row" style={{ marginTop: 14 }}>
                  <button
                    type="button"
                    className="btn"
                    onClick={() => downloadReceipt(checkedReceipt)}
                  >
                    Download proof receipt
                  </button>
                  <span className="muted" style={{ fontSize: 12 }}>
                    A JSON file with your Merkle path and the exact{' '}
                    <span className="mono">stellar</span> command to re-verify this on-chain
                    yourself.
                  </span>
                </div>
              )}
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
            <h4>Verify in your own browser</h4>
            <p>
              This page also recomputes the Merkle root locally with the same Poseidon2 parameters
              the guest and contract use, straight from your receipt — so you can confirm inclusion
              without trusting this server at all.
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
