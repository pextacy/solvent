'use client';

// Real, in-browser interaction with the deployed issuer gate, signed by a
// connected Freighter wallet. This is NOT a mock: it builds a Soroban transaction,
// simulates it (so the gate's solvency verdict — NotSolvent / StaleAttestation —
// surfaces before signing), has the wallet sign, submits it over testnet RPC, and
// polls for the result. The proof is literally on the critical path: an insolvent
// or stale attestation makes the simulation fail and no value is created.
//
// Heavy SDKs are dynamically imported inside handlers so they never load during
// SSR or the initial render — the page stays a light server component otherwise.

import { useState } from 'react';

const RPC_URL = 'https://soroban-testnet.stellar.org';
const NETWORK_PASSPHRASE = 'Test SDF Network ; September 2015';

type Msg = { kind: 'ok' | 'bad' | 'info'; text: string; href?: string };

export default function IssuerWallet({ gateId, explorer }: { gateId: string; explorer: string }) {
  const [address, setAddress] = useState<string | null>(null);
  const [amount, setAmount] = useState('1000');
  const [to, setTo] = useState('');
  const [busy, setBusy] = useState<string | null>(null);
  const [msg, setMsg] = useState<Msg | null>(null);
  const [total, setTotal] = useState<string | null>(null);
  const [balance, setBalance] = useState<string | null>(null);

  function errOf(e: unknown): string {
    if (e && typeof e === 'object' && 'message' in e) {
      const m = (e as { message?: unknown }).message;
      if (typeof m === 'string') return m;
    }
    return String(e);
  }

  async function connect() {
    setMsg(null);
    try {
      const freighter = await import('@stellar/freighter-api');
      const conn = await freighter.isConnected();
      if (conn.error || !conn.isConnected) {
        setMsg({
          kind: 'bad',
          text: 'Freighter not detected. Install the Freighter browser extension to mint here.',
          href: 'https://www.freighter.app/',
        });
        return;
      }
      const access = await freighter.requestAccess();
      if (access.error) {
        setMsg({ kind: 'bad', text: access.error.message ?? 'Wallet access was denied.' });
        return;
      }
      setAddress(access.address);
      setTo((t) => t || access.address);
      const net = await freighter.getNetwork();
      if (!net.error && net.network && net.network !== 'TESTNET') {
        setMsg({
          kind: 'info',
          text: `Freighter is on ${net.network}; this gate lives on TESTNET. Switch the wallet to testnet before minting.`,
        });
      }
      await refresh(access.address);
    } catch (e) {
      setMsg({ kind: 'bad', text: errOf(e) });
    }
  }

  // Best-effort read of total_minted and the connected account's gate balance via
  // simulation (no signature). Failures are swallowed — reads are informational.
  async function refresh(addr: string | null) {
    if (!addr) return;
    try {
      const sdk = await import('@stellar/stellar-sdk');
      const server = new sdk.rpc.Server(RPC_URL);
      const source = await server.getAccount(addr);
      const contract = new sdk.Contract(gateId);

      const read = async (method: string, args: unknown[]): Promise<string | null> => {
        const tx = new sdk.TransactionBuilder(source, {
          fee: sdk.BASE_FEE,
          networkPassphrase: NETWORK_PASSPHRASE,
        })
          .addOperation(contract.call(method, ...(args as never[])))
          .setTimeout(30)
          .build();
        const sim = await server.simulateTransaction(tx);
        if (sdk.rpc.Api.isSimulationError(sim) || !sim.result) return null;
        return String(sdk.scValToNative(sim.result.retval));
      };

      setTotal(await read('total_minted', []));
      setBalance(await read('balance', [sdk.nativeToScVal(addr, { type: 'address' })]));
    } catch {
      /* reads are best-effort */
    }
  }

  // Build, simulate (gate verdict surfaces here), sign with Freighter, submit, poll.
  async function invokeWrite(method: string, args: unknown[]): Promise<string> {
    const sdk = await import('@stellar/stellar-sdk');
    const freighter = await import('@stellar/freighter-api');
    if (!address) throw new Error('connect a wallet first');

    const server = new sdk.rpc.Server(RPC_URL);
    const source = await server.getAccount(address);
    const contract = new sdk.Contract(gateId);
    const tx = new sdk.TransactionBuilder(source, {
      fee: sdk.BASE_FEE,
      networkPassphrase: NETWORK_PASSPHRASE,
    })
      .addOperation(contract.call(method, ...(args as never[])))
      .setTimeout(60)
      .build();

    // prepareTransaction simulates + assembles; it THROWS if the gate would revert
    // (e.g. NotSolvent / StaleAttestation / NoAttestation) — the proof gating the call.
    const prepared = await server.prepareTransaction(tx);

    const signed = await freighter.signTransaction(prepared.toXDR(), {
      networkPassphrase: NETWORK_PASSPHRASE,
      address,
    });
    if (signed.error) throw new Error(signed.error.message ?? 'wallet declined to sign');

    const sent = await server.sendTransaction(
      sdk.TransactionBuilder.fromXDR(signed.signedTxXdr, NETWORK_PASSPHRASE),
    );
    if ((sent.status as string) === 'ERROR') {
      throw new Error(`submission rejected: ${JSON.stringify(sent.errorResult ?? sent.status)}`);
    }
    let got = await server.getTransaction(sent.hash);
    for (let i = 0; i < 30 && (got.status as string) === 'NOT_FOUND'; i++) {
      await new Promise((r) => setTimeout(r, 1500));
      got = await server.getTransaction(sent.hash);
    }
    if ((got.status as string) !== 'SUCCESS') {
      throw new Error(`transaction ${sent.hash} did not succeed (${got.status})`);
    }
    return sent.hash;
  }

  async function run(label: string, method: string, args: unknown[], ok: string) {
    setBusy(label);
    setMsg(null);
    try {
      const sdk = await import('@stellar/stellar-sdk');
      const built = args.map((a) =>
        typeof a === 'object' ? a : sdk.nativeToScVal(BigInt(a as string), { type: 'i128' }),
      );
      const hash = await invokeWrite(method, built);
      setMsg({ kind: 'ok', text: `${ok} — tx ${hash.slice(0, 10)}…`, href: `${explorer}/tx/${hash}` });
      await refresh(address);
    } catch (e) {
      setMsg({ kind: 'bad', text: errOf(e) });
    } finally {
      setBusy(null);
    }
  }

  async function mint() {
    const sdk = await import('@stellar/stellar-sdk');
    const recipient = (to || address || '').trim();
    if (!recipient) return setMsg({ kind: 'bad', text: 'enter a recipient address' });
    await run(
      'mint',
      'mint',
      [sdk.nativeToScVal(recipient, { type: 'address' }), amount],
      `Minted ${amount} to ${recipient.slice(0, 6)}…`,
    );
  }

  async function burn() {
    const sdk = await import('@stellar/stellar-sdk');
    if (!address) return;
    await run(
      'burn',
      'burn',
      [sdk.nativeToScVal(address, { type: 'address' }), amount],
      `Burned ${amount}`,
    );
  }

  async function transfer() {
    const sdk = await import('@stellar/stellar-sdk');
    const recipient = to.trim();
    if (!address || !recipient) return setMsg({ kind: 'bad', text: 'connect a wallet and enter a recipient' });
    await run(
      'transfer',
      'transfer',
      [
        sdk.nativeToScVal(address, { type: 'address' }),
        sdk.nativeToScVal(recipient, { type: 'address' }),
        amount,
      ],
      `Transferred ${amount} to ${recipient.slice(0, 6)}…`,
    );
  }

  return (
    <section className="card" id="try-it">
      <div className="card-head">
        <h2>Mint from your wallet</h2>
        <span className="label">Live · testnet</span>
      </div>
      <p className="muted lede">
        Connect a Freighter wallet and mint against the live gate. The call is simulated before you
        sign, so if the latest attestation is insolvent or stale the mint is rejected here — the
        proof is on the critical path, not a label.
      </p>

      {!address ? (
        <button className="primary" type="button" onClick={connect}>
          Connect Freighter
        </button>
      ) : (
        <>
          <dl className="fields">
            <dt>Connected</dt>
            <dd className="mono">{address.slice(0, 8)}…{address.slice(-6)}</dd>
            <dt>Your gate balance</dt>
            <dd className="mono">{balance ?? '—'}</dd>
            <dt>Total minted (supply)</dt>
            <dd className="mono">{total ?? '—'}</dd>
          </dl>

          <div className="inline-form" style={{ marginTop: 12 }}>
            <label className="field">
              Amount
              <input
                className="text mono"
                value={amount}
                onChange={(e) => setAmount(e.target.value.replace(/[^0-9]/g, ''))}
                inputMode="numeric"
                placeholder="1000"
              />
            </label>
            <label className="field">
              Recipient (G…)
              <input
                className="text mono"
                value={to}
                onChange={(e) => setTo(e.target.value.trim())}
                placeholder="defaults to your address"
                autoComplete="off"
              />
            </label>
          </div>

          <div className="btn-row" style={{ marginTop: 12 }}>
            <button
              className="primary"
              type="button"
              onClick={mint}
              disabled={busy !== null || !amount}
            >
              {busy === 'mint' ? 'Minting…' : 'Gated mint'}
            </button>
            <button className="btn" type="button" onClick={transfer} disabled={busy !== null || !amount}>
              {busy === 'transfer' ? 'Transferring…' : 'Transfer'}
            </button>
            <button className="btn" type="button" onClick={burn} disabled={busy !== null || !amount}>
              {busy === 'burn' ? 'Burning…' : 'Burn'}
            </button>
            <button className="btn" type="button" onClick={() => refresh(address)} disabled={busy !== null}>
              Refresh
            </button>
          </div>
        </>
      )}

      {msg && (
        <p className={`note ${msg.kind}`} style={{ marginTop: 14 }}>
          {msg.text}
          {msg.href && (
            <>
              {' '}
              <a href={msg.href} target="_blank" rel="noreferrer">
                view ↗
              </a>
            </>
          )}
        </p>
      )}
    </section>
  );
}
