'use client';

import { FormEvent, useEffect, useState } from 'react';
import { call, errText, formatInstant, formatUnix, formatXlm, Res, short, useEndpoint } from './lib';

// ---------- Backend record shapes (mirror backend/src/domain/models.rs) ----------

type Coverage = {
  custodian: string;
  paused: boolean;
  solvent: boolean | null;
  attestation: {
    onchain_id: number;
    result: boolean;
    timestamp: number;
    root: string;
    prover: string;
    reserve_sequence: number;
  } | null;
  reserves: { sequence: number; total_stroops: string; taken_at: string | null } | null;
};

type ReserveAccount = {
  id: string;
  account: string;
  label: string | null;
  created_at: string;
  // Reserve-control proof: set once the operator proves they hold the account's
  // signing key (not merely that the address shows a balance).
  control_sequence?: number | null;
  control_verified_at?: string | null;
};
type ReserveSnapshot = {
  sequence: number;
  total_stroops: string;
  taken_at: string;
  per_account: { account: string; stroops: number }[];
};
type Ledger = {
  id: string;
  label: string;
  status: string;
  root: string | null;
  account_count: number;
  // Stroops as a string to preserve precision past JS's 2^53 limit.
  liability: string | null;
  created_at: string;
  committed_at: string | null;
};
type ProofRun = {
  id: string;
  ledger_id: string;
  status: string;
  trigger: string;
  // Stroops as a string to preserve precision past JS's 2^53 limit.
  reserve_total: string | null;
  reserve_sequence: number | null;
  root: string | null;
  solvent: boolean | null;
  onchain_attestation_id: number | null;
  error: string | null;
  logs: string;
  created_at: string;
  started_at: string | null;
  finished_at: string | null;
};
type Schedule = {
  id: string;
  ledger_id: string | null;
  cron: string;
  enabled: boolean;
  last_run_at: string | null;
  next_run_at: string | null;
  updated_at: string;
};
type Custodian = {
  id: string;
  slug: string;
  name: string;
  network: string;
  contract_id: string;
  reserve_source_account: string | null;
  prover_account: string | null;
  paused: boolean;
  plan: string;
};

const PLANS = ['free', 'pro', 'enterprise'] as const;
type ApiKey = {
  id: string;
  name: string;
  key_prefix: string;
  scopes: string[];
  created_at: string;
  last_used_at: string | null;
  revoked_at: string | null;
};
type CreatedApiKey = { id: string; token: string; key_prefix: string; scopes: string[] };
type WebhookEndpoint = {
  id: string;
  url: string;
  description: string | null;
  active: boolean;
  created_at: string;
  last_used_at: string | null;
};
type WebhookDelivery = {
  id: string;
  endpoint_id: string;
  event_type: string;
  status: string;
  attempts: number;
  response_status: number | null;
  last_error: string | null;
  created_at: string;
  delivered_at: string | null;
};
type CreatedWebhook = {
  endpoint: WebhookEndpoint;
  secret: string;
  signatureHeader: string;
  note: string;
};
type Usage = {
  custodian: string;
  windowDays: number;
  totalRequests: number;
  daily: { day: string; requests: number }[];
  byKey: { apiKeyId: string; keyName: string | null; keyPrefix: string | null; requests: number }[];
};

// ---------- Small UI primitives ----------

function StatusPill({ status }: { status: string }) {
  const cls =
    status === 'done'
      ? 'ok'
      : status === 'failed'
        ? 'bad'
        : status === 'running'
          ? 'warn'
          : '';
  return <span className={`badge ${cls}`}>{status}</span>;
}

function Loading({ res }: { res: Res<unknown> }) {
  if (res.loading) return <div className="state">Loading…</div>;
  if (res.error) return <div className="error">{res.error}</div>;
  return null;
}

function Notice({ msg }: { msg: { kind: 'ok' | 'bad'; text: string } | null }) {
  if (!msg) return null;
  return <div className={`result-box ${msg.kind === 'ok' ? 'ok' : 'bad'}`}>{msg.text}</div>;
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

// ================================================================
// Connection bar — the API key lives only in the browser (sessionStorage).
// ================================================================

function useApiKey(): [string, (k: string) => void] {
  const [key, setKey] = useState('');
  useEffect(() => {
    const saved = sessionStorage.getItem('solvent.apiKey');
    if (saved) setKey(saved);
  }, []);
  const update = (k: string) => {
    setKey(k);
    if (k) sessionStorage.setItem('solvent.apiKey', k);
    else sessionStorage.removeItem('solvent.apiKey');
  };
  return [key, update];
}

// ================================================================
// Sections
// ================================================================

function CoverageSection({ slug }: { slug: string }) {
  // Public read; no key, and it loads once (no refetch trigger needed here).
  const res = useEndpoint<Coverage>(`custodians/${slug}/coverage`, '', 0);
  return (
    <section className="card">
      <div className="card-head">
        <h2>Custodian overview</h2>
        <span className="label">{slug}</span>
      </div>
      <p className="muted lede">
        The live summary for this custodian, read without a key — the same public data the dashboard
        shows, here as your operating context.
      </p>
      <Loading res={res} />
      {res.data && (
        <dl className="fields">
          <dt>Solvency</dt>
          <dd>
            {res.data.solvent === null ? (
              <span className="badge">no attestation yet</span>
            ) : res.data.solvent ? (
              <span className="badge ok">✓ Solvent</span>
            ) : (
              <span className="badge bad">✕ Insolvent</span>
            )}
          </dd>
          <dt>Submissions</dt>
          <dd>
            {res.data.paused ? (
              <span className="badge warn">Paused</span>
            ) : (
              <span className="badge ok">Open</span>
            )}
          </dd>
          <dt>Latest attestation</dt>
          <dd>{res.data.attestation ? `#${res.data.attestation.onchain_id}` : '—'}</dd>
          <dt>Latest root</dt>
          <dd className="mono">{res.data.attestation ? short(res.data.attestation.root, 12, 10) : '—'}</dd>
          <dt>Attested at</dt>
          <dd>{res.data.attestation ? formatUnix(res.data.attestation.timestamp) : '—'}</dd>
          <dt>Prover</dt>
          <dd className="mono">{res.data.attestation ? short(res.data.attestation.prover, 8, 6) : '—'}</dd>
          <dt>Reserves read at</dt>
          <dd>
            {res.data.attestation
              ? `Stellar ledger #${res.data.attestation.reserve_sequence.toLocaleString('en-US')}`
              : '—'}
          </dd>
          <dt>Reserves</dt>
          <dd>
            {res.data.reserves
              ? `${formatXlm(res.data.reserves.total_stroops)} XLM · seq #${res.data.reserves.sequence.toLocaleString('en-US')}`
              : '—'}
          </dd>
        </dl>
      )}
    </section>
  );
}

function ReserveAccountsSection({ slug, apiKey }: { slug: string; apiKey: string }) {
  const [nonce, setNonce] = useState(0);
  const res = useEndpoint<ReserveAccount[]>(`custodians/${slug}/reserve-accounts`, apiKey, nonce);
  const [account, setAccount] = useState('');
  const [label, setLabel] = useState('');
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState<{ kind: 'ok' | 'bad'; text: string } | null>(null);
  const [snap, setSnap] = useState<ReserveSnapshot | null>(null);
  // Reserve-control proof flow: which account is being proven, the fetched
  // challenge to sign, and the operator's pasted signature.
  const [proving, setProving] = useState<string | null>(null);
  const [challenge, setChallenge] = useState<
    { sequence: number; challenge: string; instructions?: string } | null
  >(null);
  const [signature, setSignature] = useState('');

  async function startProve(acc: string) {
    setMsg(null);
    setSignature('');
    setChallenge(null);
    setProving(acc);
    const { ok, status, data } = await call<{
      sequence: number;
      challenge: string;
      instructions?: string;
    }>(`custodians/${slug}/reserve-accounts/${acc}/control-challenge`, { key: apiKey });
    if (!ok) {
      setMsg({ kind: 'bad', text: errText(data, status) });
      setProving(null);
    } else {
      setChallenge(data);
    }
  }

  async function submitProof(acc: string) {
    if (!challenge) return;
    setBusy(true);
    setMsg(null);
    const { ok, status, data } = await call(`custodians/${slug}/reserve-accounts/${acc}/control`, {
      method: 'POST',
      key: apiKey,
      body: { sequence: challenge.sequence, signature: signature.trim() },
    });
    setBusy(false);
    if (!ok) setMsg({ kind: 'bad', text: errText(data, status) });
    else {
      setMsg({ kind: 'ok', text: 'Reserve-control proof verified and recorded.' });
      setProving(null);
      setChallenge(null);
      setSignature('');
      setNonce((n) => n + 1);
    }
  }

  async function add(e: FormEvent) {
    e.preventDefault();
    setBusy(true);
    setMsg(null);
    const { ok, status, data } = await call(`custodians/${slug}/reserve-accounts`, {
      method: 'POST',
      key: apiKey,
      body: { account: account.trim(), label: label.trim() || null },
    });
    setBusy(false);
    if (!ok) setMsg({ kind: 'bad', text: errText(data, status) });
    else {
      setMsg({ kind: 'ok', text: 'Reserve account added.' });
      setAccount('');
      setLabel('');
      setNonce((n) => n + 1);
    }
  }

  async function remove(acc: string) {
    setMsg(null);
    const { ok, status, data } = await call(`custodians/${slug}/reserve-accounts/${acc}`, {
      method: 'DELETE',
      key: apiKey,
    });
    if (!ok) setMsg({ kind: 'bad', text: errText(data, status) });
    else setNonce((n) => n + 1);
  }

  async function snapshot() {
    setBusy(true);
    setMsg(null);
    const { ok, status, data } = await call<ReserveSnapshot>(`custodians/${slug}/reserves/snapshot`, {
      method: 'POST',
      key: apiKey,
    });
    setBusy(false);
    if (!ok) setMsg({ kind: 'bad', text: errText(data, status) });
    else {
      setSnap(data);
      setMsg({ kind: 'ok', text: 'Live reserve snapshot taken.' });
    }
  }

  return (
    <section className="card" id="reserves">
      <div className="card-head">
        <h2>Reserve accounts</h2>
        <button className="btn" type="button" onClick={snapshot} disabled={busy}>
          {busy ? 'Working…' : 'Snapshot now'}
        </button>
      </div>
      <p className="muted lede">
        The Stellar testnet accounts whose live balances form this custodian&apos;s reserve total. A
        snapshot reads them all at the current ledger sequence.
      </p>
      <Loading res={res} />
      {res.data && res.data.length > 0 && (
        <table className="history">
          <thead>
            <tr>
              <th>Account</th>
              <th>Label</th>
              <th>Control</th>
              <th>Added</th>
              <th />
            </tr>
          </thead>
          <tbody>
            {res.data.map((a) => (
              <tr key={a.id}>
                <td className="mono">{a.account}</td>
                <td>{a.label ?? '—'}</td>
                <td>
                  {a.control_verified_at ? (
                    <span className="label" title={`Proven ${formatInstant(a.control_verified_at)}`}>
                      ✓ proven
                      {a.control_sequence
                        ? ` · #${a.control_sequence.toLocaleString('en-US')}`
                        : ''}
                    </span>
                  ) : (
                    <span className="muted">unproven</span>
                  )}
                </td>
                <td className="muted">{formatInstant(a.created_at)}</td>
                <td style={{ textAlign: 'right' }}>
                  <button
                    className="btn"
                    type="button"
                    onClick={() => startProve(a.account)}
                    disabled={busy}
                  >
                    {a.control_verified_at ? 'Re-prove' : 'Prove control'}
                  </button>{' '}
                  <button className="btn danger" type="button" onClick={() => remove(a.account)}>
                    Remove
                  </button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      {res.data && res.data.length === 0 && <div className="state">No reserve accounts yet.</div>}

      <form className="inline-form" onSubmit={add} style={{ marginTop: 18 }}>
        <label className="field">
          Stellar account (G…)
          <input
            className="text"
            value={account}
            onChange={(e) => setAccount(e.target.value)}
            placeholder="G…"
            autoComplete="off"
          />
        </label>
        <label className="field">
          Label (optional)
          <input
            className="text"
            value={label}
            onChange={(e) => setLabel(e.target.value)}
            placeholder="cold-wallet-1"
            autoComplete="off"
          />
        </label>
        <button className="primary" type="submit" disabled={busy || !account.trim()}>
          Add account
        </button>
      </form>

      {snap && (
        <div className="note" style={{ marginTop: 16 }}>
          <strong>{formatXlm(snap.total_stroops)} XLM</strong> across {snap.per_account.length}{' '}
          account(s) at ledger #{snap.sequence.toLocaleString('en-US')} ·{' '}
          {formatInstant(snap.taken_at)}
        </div>
      )}

      {proving && challenge && (
        <div className="note" style={{ marginTop: 16 }}>
          <h3 style={{ marginTop: 0 }}>
            Prove control of <span className="mono">{short(proving)}</span>
          </h3>
          <p className="muted">
            {challenge.instructions ??
              'Sign this exact UTF-8 string with the reserve account’s ed25519 secret key and paste the hex signature.'}{' '}
            This proves the custodian holds the account’s signing key — not merely that the address
            shows a balance.
          </p>
          <p className="muted">
            Challenge, bound to ledger #{challenge.sequence.toLocaleString('en-US')}:
          </p>
          <pre className="mono code">{challenge.challenge}</pre>
          <label className="field">
            Signature (hex)
            <input
              className="text mono"
              value={signature}
              onChange={(e) => setSignature(e.target.value)}
              placeholder="hex ed25519 signature of the challenge"
              autoComplete="off"
            />
          </label>
          <div className="btn-row">
            <button
              className="primary"
              type="button"
              disabled={busy || !signature.trim()}
              onClick={() => submitProof(proving)}
            >
              {busy ? 'Verifying…' : 'Submit proof'}
            </button>
            <button
              className="btn"
              type="button"
              onClick={() => {
                setProving(null);
                setChallenge(null);
              }}
            >
              Cancel
            </button>
          </div>
        </div>
      )}
      <Notice msg={msg} />
    </section>
  );
}

function LedgersSection({ slug, apiKey }: { slug: string; apiKey: string }) {
  const [nonce, setNonce] = useState(0);
  const res = useEndpoint<Ledger[]>(`custodians/${slug}/ledgers`, apiKey, nonce);
  const [label, setLabel] = useState('');
  const [entries, setEntries] = useState('');
  const [commit, setCommit] = useState(true);
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState<{ kind: 'ok' | 'bad'; text: string } | null>(null);

  async function create(e: FormEvent) {
    e.preventDefault();
    // Parse "customer_id,balance" lines into entries.
    const parsed: { customer_id: string; balance: number }[] = [];
    for (const line of entries.split('\n')) {
      const t = line.trim();
      if (!t) continue;
      const fields = t.split(',').map((x) => x.trim());
      if (fields.length !== 2) {
        setMsg({ kind: 'bad', text: `Bad line: "${t}" — expected exactly "customer_id,balance".` });
        return;
      }
      const [id, bal] = fields;
      if (!id || !/^\d+$/.test(bal)) {
        setMsg({ kind: 'bad', text: `Bad line: "${t}" — expected "customer_id,non-negative-integer".` });
        return;
      }
      // Balances cross the wire as a JSON number (the backend's i64). Anything above
      // 2^53 would silently lose precision when serialized, so reject it explicitly
      // rather than send a corrupted value.
      const n = Number(bal);
      if (!Number.isSafeInteger(n)) {
        setMsg({ kind: 'bad', text: `Balance exceeds 2^53 on line "${t}"; not safely representable.` });
        return;
      }
      parsed.push({ customer_id: id, balance: n });
    }
    if (parsed.length === 0) {
      setMsg({ kind: 'bad', text: 'Add at least one "customer_id,balance" line.' });
      return;
    }
    setBusy(true);
    setMsg(null);
    const { ok, status, data } = await call(`custodians/${slug}/ledgers`, {
      method: 'POST',
      key: apiKey,
      body: { label: label.trim(), entries: parsed, commit },
    });
    setBusy(false);
    if (!ok) setMsg({ kind: 'bad', text: errText(data, status) });
    else {
      setMsg({ kind: 'ok', text: `Ledger created${commit ? ' and committed' : ''}.` });
      setLabel('');
      setEntries('');
      setNonce((n) => n + 1);
    }
  }

  async function doCommit(id: string) {
    setMsg(null);
    const { ok, status, data } = await call(`custodians/${slug}/ledgers/${id}/commit`, {
      method: 'POST',
      key: apiKey,
    });
    if (!ok) setMsg({ kind: 'bad', text: errText(data, status) });
    else setNonce((n) => n + 1);
  }

  return (
    <section className="card" id="ledgers">
      <h2>Ledgers</h2>
      <p className="muted lede">
        A ledger is a set of customer balances. Committing it builds the Poseidon2 Merkle-sum tree
        and fixes the root that a proof attests to.
      </p>
      <Loading res={res} />
      {res.data && res.data.length > 0 && (
        <table className="history">
          <thead>
            <tr>
              <th>Label</th>
              <th>Status</th>
              <th>Accounts</th>
              <th>Liability</th>
              <th>Root</th>
              <th>Committed</th>
              <th />
            </tr>
          </thead>
          <tbody>
            {res.data.map((l) => (
              <tr key={l.id}>
                <td>{l.label}</td>
                <td>
                  {l.status === 'committed' ? (
                    <span className="badge ok">committed</span>
                  ) : (
                    <span className="badge warn">{l.status}</span>
                  )}
                </td>
                <td>{l.account_count}</td>
                <td>{l.liability !== null ? formatXlm(l.liability) : '—'}</td>
                <td className="mono">{short(l.root, 8, 6)}</td>
                <td className="muted">{formatInstant(l.committed_at)}</td>
                <td style={{ textAlign: 'right' }}>
                  {l.status !== 'committed' && (
                    <button className="btn" type="button" onClick={() => doCommit(l.id)}>
                      Commit
                    </button>
                  )}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      {res.data && res.data.length === 0 && <div className="state">No ledgers yet.</div>}

      <form className="inclusion" onSubmit={create} style={{ marginTop: 18 }}>
        <label className="field">
          Ledger label
          <input
            className="text"
            value={label}
            onChange={(e) => setLabel(e.target.value)}
            placeholder="2026-q2"
            autoComplete="off"
          />
        </label>
        <label className="field">
          Entries — one &quot;customer_id,balance&quot; per line
          <textarea
            className="text textarea"
            value={entries}
            onChange={(e) => setEntries(e.target.value)}
            placeholder={'cust-0001,1500000000\ncust-0002,820000000'}
            rows={5}
          />
        </label>
        <label className="checkrow">
          <input type="checkbox" checked={commit} onChange={(e) => setCommit(e.target.checked)} />
          Commit immediately (build the Merkle tree)
        </label>
        <button className="primary" type="submit" disabled={busy || !label.trim()}>
          {busy ? 'Creating…' : 'Create ledger'}
        </button>
      </form>
      <Notice msg={msg} />
    </section>
  );
}

// Fetches a single proof run live from `GET /proof-runs/:run_id` — fuller and
// fresher than the row in the list (a running run's logs and timestamps update
// without reloading the whole table). Refresh re-reads the same live endpoint.
function ProofRunDetail({ slug, apiKey, runId }: { slug: string; apiKey: string; runId: string }) {
  const [nonce, setNonce] = useState(0);
  const res = useEndpoint<ProofRun>(`custodians/${slug}/proof-runs/${runId}`, apiKey, nonce);
  const r = res.data;
  return (
    <div className="note" style={{ marginTop: 14 }}>
      <div className="card-head">
        <span className="label">Run {short(runId, 8, 6)}</span>
        <button className="btn" type="button" onClick={() => setNonce((n) => n + 1)}>
          Refresh
        </button>
      </div>
      <Loading res={res} />
      {r && (
        <>
          <dl className="fields">
            <dt>Status</dt>
            <dd>
              <StatusPill status={r.status} /> · {r.trigger}
            </dd>
            <dt>Ledger id</dt>
            <dd className="mono">{r.ledger_id}</dd>
            <dt>Root</dt>
            <dd className="mono">{r.root ?? '—'}</dd>
            <dt>Solvent</dt>
            <dd>{r.solvent === null ? '—' : r.solvent ? '✓ yes' : '✕ no'}</dd>
            <dt>On-chain attestation</dt>
            <dd>{r.onchain_attestation_id !== null ? `#${r.onchain_attestation_id}` : '—'}</dd>
            <dt>Reserve total</dt>
            <dd>{r.reserve_total !== null ? `${formatXlm(r.reserve_total)} XLM` : '—'}</dd>
            <dt>Reserve sequence</dt>
            <dd>{r.reserve_sequence !== null ? `#${r.reserve_sequence.toLocaleString('en-US')}` : '—'}</dd>
            <dt>Created</dt>
            <dd className="muted">{formatInstant(r.created_at)}</dd>
            <dt>Started</dt>
            <dd className="muted">{formatInstant(r.started_at)}</dd>
            <dt>Finished</dt>
            <dd className="muted">{formatInstant(r.finished_at)}</dd>
          </dl>
          {r.error && <div className="error" style={{ marginTop: 10 }}>{r.error}</div>}
          {r.logs && <pre className="logs">{r.logs}</pre>}
        </>
      )}
    </div>
  );
}

function ProofRunsSection({ slug, apiKey }: { slug: string; apiKey: string }) {
  const [nonce, setNonce] = useState(0);
  const res = useEndpoint<ProofRun[]>(`custodians/${slug}/proof-runs?limit=25`, apiKey, nonce);
  const [ledgerId, setLedgerId] = useState('');
  const [busy, setBusy] = useState(false);
  const [open, setOpen] = useState<string | null>(null);
  const [msg, setMsg] = useState<{ kind: 'ok' | 'bad'; text: string } | null>(null);

  async function trigger(e: FormEvent) {
    e.preventDefault();
    setBusy(true);
    setMsg(null);
    const { ok, status, data } = await call(`custodians/${slug}/proof-runs`, {
      method: 'POST',
      key: apiKey,
      body: { ledger_id: ledgerId.trim() || null },
    });
    setBusy(false);
    if (!ok) setMsg({ kind: 'bad', text: errText(data, status) });
    else {
      setMsg({ kind: 'ok', text: 'Proof run enqueued.' });
      setLedgerId('');
      setNonce((n) => n + 1);
    }
  }

  return (
    <section className="card" id="proofs">
      <div className="card-head">
        <h2>Proof runs</h2>
        <button className="btn" type="button" onClick={() => setNonce((n) => n + 1)}>
          Refresh
        </button>
      </div>
      <p className="muted lede">
        Each run proves a committed ledger with RISC Zero and submits the attestation on-chain.
        Trigger one against the latest committed ledger, or pin a specific ledger id.
      </p>
      <Loading res={res} />
      {res.data && res.data.length > 0 && (
        <table className="history">
          <thead>
            <tr>
              <th>Status</th>
              <th>Trigger</th>
              <th>Solvent</th>
              <th>Att. id</th>
              <th>Created</th>
              <th />
            </tr>
          </thead>
          <tbody>
            {res.data.map((r) => (
              <tr key={r.id}>
                <td>
                  <StatusPill status={r.status} />
                </td>
                <td>{r.trigger}</td>
                <td>{r.solvent === null ? '—' : r.solvent ? '✓' : '✕'}</td>
                <td>{r.onchain_attestation_id ?? '—'}</td>
                <td className="muted">{formatInstant(r.created_at)}</td>
                <td style={{ textAlign: 'right' }}>
                  <button
                    className="btn"
                    type="button"
                    onClick={() => setOpen(open === r.id ? null : r.id)}
                  >
                    {open === r.id ? 'Hide' : 'Details'}
                  </button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      {res.data && res.data.length === 0 && <div className="state">No proof runs yet.</div>}

      {res.data && open && <ProofRunDetail slug={slug} apiKey={apiKey} runId={open} />}

      <form className="inline-form" onSubmit={trigger} style={{ marginTop: 18 }}>
        <label className="field">
          Ledger id (optional — defaults to latest committed)
          <input
            className="text"
            value={ledgerId}
            onChange={(e) => setLedgerId(e.target.value)}
            placeholder="uuid or blank"
            autoComplete="off"
          />
        </label>
        <button className="primary" type="submit" disabled={busy}>
          {busy ? 'Enqueuing…' : 'Trigger proof run'}
        </button>
      </form>
      <Notice msg={msg} />
    </section>
  );
}

function ScheduleSection({ slug, apiKey }: { slug: string; apiKey: string }) {
  const [nonce, setNonce] = useState(0);
  const res = useEndpoint<Schedule | null>(`custodians/${slug}/schedule`, apiKey, nonce);
  const [cron, setCron] = useState('');
  const [enabled, setEnabled] = useState(true);
  const [ledgerId, setLedgerId] = useState('');
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState<{ kind: 'ok' | 'bad'; text: string } | null>(null);

  useEffect(() => {
    if (res.data) {
      setCron(res.data.cron);
      setEnabled(res.data.enabled);
      setLedgerId(res.data.ledger_id ?? '');
    }
  }, [res.data]);

  async function save(e: FormEvent) {
    e.preventDefault();
    setBusy(true);
    setMsg(null);
    const { ok, status, data } = await call(`custodians/${slug}/schedule`, {
      method: 'PUT',
      key: apiKey,
      body: { cron: cron.trim(), enabled, ledger_id: ledgerId.trim() || null },
    });
    setBusy(false);
    if (!ok) setMsg({ kind: 'bad', text: errText(data, status) });
    else {
      setMsg({ kind: 'ok', text: 'Schedule saved.' });
      setNonce((n) => n + 1);
    }
  }

  return (
    <section className="card" id="schedule">
      <h2>Automated schedule</h2>
      <p className="muted lede">
        A cron schedule (6 fields: sec min hour day month dow) that triggers proof runs
        automatically. Leave the ledger id blank to always prove the latest committed ledger.
      </p>
      <Loading res={res} />
      {res.data && (
        <dl className="fields" style={{ marginBottom: 16 }}>
          <dt>Current</dt>
          <dd>
            <span className="mono">{res.data.cron}</span>{' '}
            {res.data.enabled ? (
              <span className="badge ok">enabled</span>
            ) : (
              <span className="badge warn">disabled</span>
            )}
          </dd>
          <dt>Last run</dt>
          <dd className="muted">{formatInstant(res.data.last_run_at)}</dd>
          <dt>Next run</dt>
          <dd className="muted">{formatInstant(res.data.next_run_at)}</dd>
        </dl>
      )}
      <form className="inline-form" onSubmit={save}>
        <label className="field">
          Cron (6 fields)
          <input
            className="text"
            value={cron}
            onChange={(e) => setCron(e.target.value)}
            placeholder="0 0 0 * * *"
            autoComplete="off"
          />
        </label>
        <label className="field">
          Ledger id (optional)
          <input
            className="text"
            value={ledgerId}
            onChange={(e) => setLedgerId(e.target.value)}
            placeholder="uuid or blank"
            autoComplete="off"
          />
        </label>
        <label className="checkrow">
          <input type="checkbox" checked={enabled} onChange={(e) => setEnabled(e.target.checked)} />
          Enabled
        </label>
        <button className="primary" type="submit" disabled={busy || !cron.trim()}>
          {busy ? 'Saving…' : 'Save schedule'}
        </button>
      </form>
      <Notice msg={msg} />
    </section>
  );
}

function WebhooksSection({ slug, apiKey }: { slug: string; apiKey: string }) {
  const [nonce, setNonce] = useState(0);
  const res = useEndpoint<WebhookEndpoint[]>(`custodians/${slug}/webhooks`, apiKey, nonce);
  const [url, setUrl] = useState('');
  const [description, setDescription] = useState('');
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState<{ kind: 'ok' | 'bad'; text: string } | null>(null);
  const [created, setCreated] = useState<CreatedWebhook | null>(null);
  const [showLog, setShowLog] = useState(false);
  const log = useEndpoint<WebhookDelivery[]>(
    showLog ? `custodians/${slug}/webhooks/deliveries?limit=50` : null,
    apiKey,
    nonce,
  );

  async function add(e: FormEvent) {
    e.preventDefault();
    setBusy(true);
    setMsg(null);
    setCreated(null);
    const { ok, status, data } = await call<CreatedWebhook>(`custodians/${slug}/webhooks`, {
      method: 'POST',
      key: apiKey,
      body: { url: url.trim(), description: description.trim() || null },
    });
    setBusy(false);
    if (!ok) setMsg({ kind: 'bad', text: errText(data, status) });
    else {
      setCreated(data);
      setUrl('');
      setDescription('');
      setNonce((n) => n + 1);
    }
  }

  async function remove(id: string) {
    setMsg(null);
    const { ok, status, data } = await call(`custodians/${slug}/webhooks/${id}`, {
      method: 'DELETE',
      key: apiKey,
    });
    if (!ok) setMsg({ kind: 'bad', text: errText(data, status) });
    else setNonce((n) => n + 1);
  }

  async function sendTest(id: string) {
    setMsg(null);
    setBusy(true);
    const { ok, status, data } = await call<{
      delivered: boolean;
      responseStatus: number | null;
      error: string | null;
    }>(`custodians/${slug}/webhooks/${id}/test`, { method: 'POST', key: apiKey });
    setBusy(false);
    if (!ok) {
      setMsg({ kind: 'bad', text: errText(data, status) });
    } else if (data.delivered) {
      setMsg({
        kind: 'ok',
        text: `Test delivered — receiver returned HTTP ${data.responseStatus ?? '2xx'}.`,
      });
    } else {
      setMsg({
        kind: 'bad',
        text: `Test not delivered: ${data.error ?? `HTTP ${data.responseStatus ?? '?'}`}.`,
      });
    }
    setNonce((n) => n + 1);
  }

  return (
    <section className="card" id="webhooks">
      <div className="card-head">
        <h2>Webhook alerts</h2>
        <button className="btn" type="button" onClick={() => setShowLog((s) => !s)}>
          {showLog ? 'Hide deliveries' : 'Delivery log'}
        </button>
      </div>
      <p className="muted lede">
        Get a signed POST the instant this custodian&apos;s solvency status changes — insolvent, a
        stale proof, or a drop in reserves. Every payload is HMAC-SHA256 signed with the endpoint
        secret (header <span className="mono">X-Solvent-Signature</span>) so your receiver can verify
        it came from Solvent. Delivery is at-least-once with retries.
      </p>
      <Loading res={res} />
      {res.data && res.data.length > 0 && (
        <table className="history">
          <thead>
            <tr>
              <th>Endpoint</th>
              <th>Label</th>
              <th>State</th>
              <th>Last delivery</th>
              <th />
            </tr>
          </thead>
          <tbody>
            {res.data.map((w) => (
              <tr key={w.id}>
                <td className="mono">{short(w.url, 28, 12)}</td>
                <td>{w.description ?? '—'}</td>
                <td>
                  {w.active ? (
                    <span className="badge ok">active</span>
                  ) : (
                    <span className="badge warn">inactive</span>
                  )}
                </td>
                <td className="muted">{formatInstant(w.last_used_at)}</td>
                <td style={{ textAlign: 'right' }}>
                  <button
                    className="btn"
                    type="button"
                    onClick={() => sendTest(w.id)}
                    disabled={busy}
                  >
                    Send test
                  </button>{' '}
                  <button className="btn danger" type="button" onClick={() => remove(w.id)}>
                    Remove
                  </button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      {res.data && res.data.length === 0 && <div className="state">No webhook endpoints yet.</div>}

      <form className="inline-form" onSubmit={add} style={{ marginTop: 18 }}>
        <label className="field">
          Endpoint URL (https)
          <input
            className="text"
            value={url}
            onChange={(e) => setUrl(e.target.value)}
            placeholder="https://hooks.example.com/solvent"
            autoComplete="off"
          />
        </label>
        <label className="field">
          Label (optional)
          <input
            className="text"
            value={description}
            onChange={(e) => setDescription(e.target.value)}
            placeholder="pagerduty-prod"
            autoComplete="off"
          />
        </label>
        <button className="primary" type="submit" disabled={busy || !url.trim()}>
          {busy ? 'Adding…' : 'Add endpoint'}
        </button>
      </form>

      {created && (
        <div className="result-box ok" style={{ marginTop: 14 }}>
          <strong>Endpoint added — copy the signing secret now.</strong>
          <div className="root-box" style={{ marginTop: 8 }}>
            <code>{created.secret}</code>
            <CopyButton value={created.secret} />
          </div>
          <div className="muted" style={{ marginTop: 6, fontSize: 13 }}>
            Verify each delivery by recomputing{' '}
            <span className="mono">HMAC-SHA256(secret, raw_body)</span> and comparing it to the{' '}
            <span className="mono">{created.signatureHeader}</span> header. This secret will not be
            shown again.
          </div>
        </div>
      )}

      {showLog && (
        <div className="note" style={{ marginTop: 16 }}>
          <h3 style={{ marginTop: 0 }}>Recent deliveries</h3>
          <Loading res={log} />
          {log.data && log.data.length > 0 && (
            <table className="history">
              <thead>
                <tr>
                  <th>Event</th>
                  <th>Status</th>
                  <th>Attempts</th>
                  <th>HTTP</th>
                  <th>Created</th>
                  <th>Delivered</th>
                </tr>
              </thead>
              <tbody>
                {log.data.map((d) => (
                  <tr key={d.id}>
                    <td className="mono">{d.event_type}</td>
                    <td>
                      {d.status === 'delivered' ? (
                        <span className="badge ok">delivered</span>
                      ) : d.status === 'failed' ? (
                        <span className="badge bad">failed</span>
                      ) : (
                        <span className="badge warn">{d.status}</span>
                      )}
                    </td>
                    <td>{d.attempts}</td>
                    <td>{d.response_status ?? '—'}</td>
                    <td className="muted">{formatInstant(d.created_at)}</td>
                    <td className="muted">{formatInstant(d.delivered_at)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
          {log.data && log.data.length === 0 && (
            <div className="state">No deliveries yet — they appear on the next status change.</div>
          )}
        </div>
      )}
      <Notice msg={msg} />
    </section>
  );
}

function UsageSection({ slug, apiKey }: { slug: string; apiKey: string }) {
  const [days, setDays] = useState(30);
  const [nonce, setNonce] = useState(0);
  const res = useEndpoint<Usage>(`custodians/${slug}/usage?days=${days}`, apiKey, nonce);

  const maxDaily = res.data ? Math.max(1, ...res.data.daily.map((d) => d.requests)) : 1;

  return (
    <section className="card" id="usage">
      <div className="card-head">
        <h2>API usage</h2>
        <div className="btn-row">
          {[7, 30, 90].map((d) => (
            <button
              key={d}
              type="button"
              className={`btn${days === d ? ' primary' : ''}`}
              onClick={() => setDays(d)}
            >
              {d}d
            </button>
          ))}
          <button className="btn" type="button" onClick={() => setNonce((n) => n + 1)}>
            Refresh
          </button>
        </div>
      </div>
      <p className="muted lede">
        Metered, billable API requests for this custodian — counted from real authenticated calls,
        rolled up per day and per key. This is the usage a usage-based plan is billed from.
      </p>
      <Loading res={res} />
      {res.data && (
        <>
          <div className="note" style={{ marginBottom: 16 }}>
            <strong>{res.data.totalRequests.toLocaleString('en-US')}</strong> request
            {res.data.totalRequests === 1 ? '' : 's'} in the last {res.data.windowDays} days.
          </div>

          {res.data.daily.length > 0 ? (
            <table className="history">
              <thead>
                <tr>
                  <th>Day (UTC)</th>
                  <th>Requests</th>
                  <th style={{ width: '40%' }} />
                </tr>
              </thead>
              <tbody>
                {res.data.daily.map((d) => (
                  <tr key={d.day}>
                    <td className="mono">{d.day}</td>
                    <td>{d.requests.toLocaleString('en-US')}</td>
                    <td>
                      <div
                        aria-hidden
                        style={{
                          height: 8,
                          borderRadius: 2,
                          background: 'var(--primary)',
                          width: `${Math.round((d.requests / maxDaily) * 100)}%`,
                          minWidth: d.requests > 0 ? 2 : 0,
                        }}
                      />
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          ) : (
            <div className="state">No usage recorded in this window yet.</div>
          )}

          {res.data.byKey.length > 0 && (
            <>
              <div className="label" style={{ margin: '18px 0 8px' }}>
                By API key
              </div>
              <table className="history">
                <thead>
                  <tr>
                    <th>Key</th>
                    <th>Prefix</th>
                    <th>Requests</th>
                  </tr>
                </thead>
                <tbody>
                  {res.data.byKey.map((k) => (
                    <tr key={k.apiKeyId}>
                      <td>{k.keyName ?? short(k.apiKeyId, 8, 6)}</td>
                      <td className="mono">{k.keyPrefix ?? '—'}</td>
                      <td>{k.requests.toLocaleString('en-US')}</td>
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

function ControlsSection({ slug, apiKey }: { slug: string; apiKey: string }) {
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState<{ kind: 'ok' | 'bad'; text: string } | null>(null);

  async function setPaused(paused: boolean) {
    setBusy(true);
    setMsg(null);
    const { ok, status, data } = await call(`custodians/${slug}/${paused ? 'pause' : 'unpause'}`, {
      method: 'POST',
      key: apiKey,
    });
    setBusy(false);
    if (!ok) setMsg({ kind: 'bad', text: errText(data, status) });
    else setMsg({ kind: 'ok', text: paused ? 'Custodian paused.' : 'Custodian unpaused.' });
  }

  return (
    <section className="card" id="controls">
      <h2>Controls</h2>
      <p className="muted lede">
        Pausing blocks new proof submissions for this custodian without deleting any data — a safety
        valve. Unpause to resume.
      </p>
      <div className="btn-row">
        <button className="btn danger" type="button" onClick={() => setPaused(true)} disabled={busy}>
          Pause submissions
        </button>
        <button className="btn" type="button" onClick={() => setPaused(false)} disabled={busy}>
          Unpause
        </button>
      </div>
      <Notice msg={msg} />
    </section>
  );
}

// ================================================================
// Admin sections (global ADMIN_API_KEY)
// ================================================================

function AdminSection({ slug, apiKey }: { slug: string; apiKey: string }) {
  const [nonce, setNonce] = useState(0);
  const custodians = useEndpoint<Custodian[]>('admin/custodians', apiKey, nonce);
  const keys = useEndpoint<ApiKey[]>(`admin/custodians/${slug}/api-keys`, apiKey, nonce);

  // New custodian form
  const [c, setC] = useState({ slug: '', name: '', contract_id: '' });
  const [cBusy, setCBusy] = useState(false);
  const [cMsg, setCMsg] = useState<{ kind: 'ok' | 'bad'; text: string } | null>(null);

  // New API key form
  const [keyName, setKeyName] = useState('');
  const [keyScope, setKeyScope] = useState('operator');
  const [kBusy, setKBusy] = useState(false);
  const [kMsg, setKMsg] = useState<{ kind: 'ok' | 'bad'; text: string } | null>(null);
  const [created, setCreated] = useState<CreatedApiKey | null>(null);

  async function addCustodian(e: FormEvent) {
    e.preventDefault();
    setCBusy(true);
    setCMsg(null);
    const { ok, status, data } = await call('admin/custodians', {
      method: 'POST',
      key: apiKey,
      body: { slug: c.slug.trim(), name: c.name.trim(), contract_id: c.contract_id.trim() },
    });
    setCBusy(false);
    if (!ok) setCMsg({ kind: 'bad', text: errText(data, status) });
    else {
      setCMsg({ kind: 'ok', text: 'Custodian onboarded.' });
      setC({ slug: '', name: '', contract_id: '' });
      setNonce((n) => n + 1);
    }
  }

  async function addKey(e: FormEvent) {
    e.preventDefault();
    setKBusy(true);
    setKMsg(null);
    setCreated(null);
    const { ok, status, data } = await call<CreatedApiKey>(`admin/custodians/${slug}/api-keys`, {
      method: 'POST',
      key: apiKey,
      body: { name: keyName.trim(), scopes: [keyScope] },
    });
    setKBusy(false);
    if (!ok) setKMsg({ kind: 'bad', text: errText(data, status) });
    else {
      setCreated(data);
      setKeyName('');
      setNonce((n) => n + 1);
    }
  }

  async function revoke(id: string) {
    const { ok, status, data } = await call(`admin/custodians/${slug}/api-keys/${id}/revoke`, {
      method: 'POST',
      key: apiKey,
    });
    if (!ok) setKMsg({ kind: 'bad', text: errText(data, status) });
    else setNonce((n) => n + 1);
  }

  async function setPlan(custSlug: string, plan: string) {
    const { ok, status, data } = await call(`admin/custodians/${custSlug}/plan`, {
      method: 'PUT',
      key: apiKey,
      body: { plan },
    });
    if (!ok) setCMsg({ kind: 'bad', text: errText(data, status) });
    else {
      setCMsg({ kind: 'ok', text: `${custSlug} moved to the ${plan} plan.` });
      setNonce((n) => n + 1);
    }
  }

  return (
    <>
      <section className="card" id="custodians">
        <h2>Custodians</h2>
        <p className="muted lede">
          Admin-only. Every custodian is an isolated tenant with its own contract, reserves, and
          keys. Requires a key with the <span className="mono">admin</span> scope.
        </p>
        <Loading res={custodians} />
        {custodians.data && custodians.data.length > 0 && (
          <table className="history">
            <thead>
              <tr>
                <th>Slug</th>
                <th>Name</th>
                <th>Network</th>
                <th>Contract</th>
                <th>Reserve source</th>
                <th>Prover</th>
                <th>Plan</th>
                <th>State</th>
              </tr>
            </thead>
            <tbody>
              {custodians.data.map((cust) => (
                <tr key={cust.id}>
                  <td className="mono">{cust.slug}</td>
                  <td>{cust.name}</td>
                  <td>{cust.network}</td>
                  <td className="mono">{short(cust.contract_id, 8, 6)}</td>
                  <td className="mono">{cust.reserve_source_account ? short(cust.reserve_source_account, 6, 4) : '—'}</td>
                  <td className="mono">{cust.prover_account ? short(cust.prover_account, 6, 4) : '—'}</td>
                  <td>
                    <select
                      className="text"
                      value={PLANS.includes(cust.plan as (typeof PLANS)[number]) ? cust.plan : 'free'}
                      onChange={(e) => setPlan(cust.slug, e.target.value)}
                    >
                      {PLANS.map((p) => (
                        <option key={p} value={p}>
                          {p}
                        </option>
                      ))}
                    </select>
                  </td>
                  <td>
                    {cust.paused ? (
                      <span className="badge warn">paused</span>
                    ) : (
                      <span className="badge ok">open</span>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
        <form className="inline-form" onSubmit={addCustodian} style={{ marginTop: 18 }}>
          <label className="field">
            Slug
            <input
              className="text"
              value={c.slug}
              onChange={(e) => setC({ ...c, slug: e.target.value })}
              placeholder="acme"
              autoComplete="off"
            />
          </label>
          <label className="field">
            Name
            <input
              className="text"
              value={c.name}
              onChange={(e) => setC({ ...c, name: e.target.value })}
              placeholder="Acme Custody"
              autoComplete="off"
            />
          </label>
          <label className="field">
            Contract id (C…)
            <input
              className="text"
              value={c.contract_id}
              onChange={(e) => setC({ ...c, contract_id: e.target.value })}
              placeholder="C…"
              autoComplete="off"
            />
          </label>
          <button
            className="primary"
            type="submit"
            disabled={cBusy || !c.slug.trim() || !c.name.trim() || !c.contract_id.trim()}
          >
            {cBusy ? 'Onboarding…' : 'Onboard custodian'}
          </button>
        </form>
        <Notice msg={cMsg} />
      </section>

      <section className="card" id="apikeys">
        <h2>API keys — {slug}</h2>
        <p className="muted lede">
          Issue and revoke per-custodian operator keys. The raw token is shown once, at creation —
          copy it then; it is never stored in readable form.
        </p>
        <Loading res={keys} />
        {keys.data && keys.data.length > 0 && (
          <table className="history">
            <thead>
              <tr>
                <th>Name</th>
                <th>Prefix</th>
                <th>Scopes</th>
                <th>Last used</th>
                <th>State</th>
                <th />
              </tr>
            </thead>
            <tbody>
              {keys.data.map((k) => (
                <tr key={k.id}>
                  <td>{k.name}</td>
                  <td className="mono">{k.key_prefix}</td>
                  <td className="mono">{k.scopes.join(', ')}</td>
                  <td className="muted">{formatInstant(k.last_used_at)}</td>
                  <td>
                    {k.revoked_at ? (
                      <span className="badge bad">revoked</span>
                    ) : (
                      <span className="badge ok">active</span>
                    )}
                  </td>
                  <td style={{ textAlign: 'right' }}>
                    {!k.revoked_at && (
                      <button className="btn danger" type="button" onClick={() => revoke(k.id)}>
                        Revoke
                      </button>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
        <form className="inline-form" onSubmit={addKey} style={{ marginTop: 18 }}>
          <label className="field">
            Key name
            <input
              className="text"
              value={keyName}
              onChange={(e) => setKeyName(e.target.value)}
              placeholder="ci-prover"
              autoComplete="off"
            />
          </label>
          <label className="field">
            Scope
            <select className="text" value={keyScope} onChange={(e) => setKeyScope(e.target.value)}>
              <option value="read">read</option>
              <option value="operator">operator</option>
              <option value="admin">admin</option>
            </select>
          </label>
          <button className="primary" type="submit" disabled={kBusy || !keyName.trim()}>
            {kBusy ? 'Creating…' : 'Create key'}
          </button>
        </form>
        {created && (
          <div className="result-box ok" style={{ marginTop: 14 }}>
            <strong>Key created — copy it now.</strong>
            <div className="root-box" style={{ marginTop: 8 }}>
              <code>{created.token}</code>
              <CopyButton value={created.token} />
            </div>
            <div className="muted" style={{ marginTop: 6, fontSize: 13 }}>
              Scopes: {created.scopes.join(', ')}. This token will not be shown again.
            </div>
          </div>
        )}
        <Notice msg={kMsg} />
      </section>
    </>
  );
}

// ================================================================
// Top-level console
// ================================================================

export default function OperatorConsole() {
  const [slug, setSlug] = useState<string | null>(null);
  const [slugError, setSlugError] = useState<string | null>(null);
  const [apiKey, setApiKey] = useApiKey();
  const [keyInput, setKeyInput] = useState('');
  const [showAdmin, setShowAdmin] = useState(false);

  useEffect(() => {
    fetch('/api/meta', { cache: 'no-store' })
      .then((r) => r.json())
      .then((j: { slug: string | null; error?: string }) => {
        if (j.slug) setSlug(j.slug);
        else setSlugError(j.error ?? 'custodian not configured');
      })
      .catch((e) => setSlugError(e instanceof Error ? e.message : String(e)));
  }, []);

  const connected = apiKey.length > 0;

  return (
    <>
      <header className="hero" id="overview">
        <h1>
          Operator <span className="accent">console</span>
        </h1>
        <p>
          Drive the Solvent backend: manage reserve accounts, build and commit ledgers, trigger and
          watch proof runs, schedule re-attestation, and pause submissions. Admin keys can also
          onboard custodians and issue keys.
        </p>
      </header>

      <section className="card">
        <div className="card-head">
          <h2>Connection</h2>
          {slug && <span className="net-pill"><span className="net-dot" aria-hidden />{slug}</span>}
        </div>
        {slugError && (
          <div className="error" style={{ marginBottom: 12 }}>
            Backend not configured: {slugError}
          </div>
        )}
        <p className="muted lede">
          Paste a per-custodian operator API key (or the admin key). It is held only in this browser
          tab and sent as a Bearer token to the backend, which enforces auth — this page never stores
          it server-side. Public reads work without a key.
        </p>
        {connected ? (
          <div className="btn-row">
            <span className="badge ok">● Connected · key {apiKey.slice(0, 8)}…</span>
            <button
              className="btn danger"
              type="button"
              onClick={() => {
                setApiKey('');
                setKeyInput('');
              }}
            >
              Disconnect
            </button>
          </div>
        ) : (
          <form
            className="inline-form"
            onSubmit={(e) => {
              e.preventDefault();
              setApiKey(keyInput.trim());
            }}
          >
            <label className="field">
              API key
              <input
                className="text"
                type="password"
                value={keyInput}
                onChange={(e) => setKeyInput(e.target.value)}
                placeholder="solv_…"
                autoComplete="off"
              />
            </label>
            <button className="primary" type="submit" disabled={!keyInput.trim()}>
              Connect
            </button>
          </form>
        )}
      </section>

      {!slug ? (
        <section className="card">
          <div className="state">Loading backend configuration…</div>
        </section>
      ) : (
        <>
          <CoverageSection slug={slug} />
          {connected ? (
            <>
              <ReserveAccountsSection slug={slug} apiKey={apiKey} />
              <LedgersSection slug={slug} apiKey={apiKey} />
              <ProofRunsSection slug={slug} apiKey={apiKey} />
              <ScheduleSection slug={slug} apiKey={apiKey} />
              <WebhooksSection slug={slug} apiKey={apiKey} />
              <UsageSection slug={slug} apiKey={apiKey} />
              <ControlsSection slug={slug} apiKey={apiKey} />

              <section className="card">
                <div className="card-head">
                  <h2>Admin</h2>
                  <button className="btn" type="button" onClick={() => setShowAdmin((s) => !s)}>
                    {showAdmin ? 'Hide' : 'Show'}
                  </button>
                </div>
                <p className="muted lede">
                  Custodian onboarding and API-key management. These require a key with the{' '}
                  <span className="mono">admin</span> scope; an operator key will get a 403 here.
                </p>
              </section>
              {showAdmin && <AdminSection slug={slug} apiKey={apiKey} />}
            </>
          ) : (
            <section className="card">
              <div className="note">
                <strong>Connect to manage.</strong> Enter an operator or admin API key above to load
                reserve accounts, ledgers, proof runs, the schedule, and controls.
              </div>
            </section>
          )}
        </>
      )}
    </>
  );
}
