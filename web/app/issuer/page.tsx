import type { Metadata } from 'next';

import IssuerWallet from './IssuerWallet';

export const metadata: Metadata = {
  title: 'Issuer gate',
  description:
    'A Soroban contract that only mints while Solvent’s on-chain solvency attestation is current and solvent — the proof on the critical path of issuance.',
};

// The live, deployed example issuer gate. Everything here is real on testnet and
// independently verifiable: run the commands, or open the explorer links.
const GATE_ID = 'CAM6U4TQ5NE67WQRRMJCT7EZZBNCQYIGFJIHN5W5SBWMFMOF2EXUWGEV';
const STRICT_GATE_ID = 'CATD6CRF5BFYIM6CZVPO7IZFLJBPHWU4LR5UQIOPTZSBTLDHJIZJKXAT';
const SOLVENT_ID = 'CC6NJIWXWAZA3PJB3A76MLY6W7CNTBGYLWUZGYT754BYW3LWHUM4UCGQ';
const MINT_TX = 'de36e0df96fe1abac5a4a546a5dc09b897eab6d370d4d6de451c795650054c07';
const EXPLORER = 'https://stellar.expert/explorer/testnet';

export default function IssuerPage() {
  return (
    <>
      <header className="hero compact" id="overview">
        <h1>
          The proof, on the <span className="accent">critical path</span> of issuance
        </h1>
        <p>
          An example issuer gate: a separate Soroban contract that only mints new units while
          Solvent’s on-chain attestation currently proves solvency (R ≥ L) and is fresh. If the
          latest proof is missing, reports insolvency, or is stale, the mint reverts. The
          zero-knowledge proof is not a dashboard widget here — it controls whether value can be
          created.
        </p>
      </header>

      <section className="card">
        <div className="card-head">
          <h2>How the gate works</h2>
          <span className="label">Cross-contract</span>
        </div>
        <p className="muted lede">
          On every <span className="mono">mint</span>, the gate makes a cross-contract call to
          Solvent’s <span className="mono">latest()</span> and reads the attested solvency verdict.
          It mints only if the verdict is solvent and the attestation is within its freshness window;
          otherwise it reverts with <span className="mono">NotSolvent</span>,{' '}
          <span className="mono">StaleAttestation</span>, or <span className="mono">NoAttestation</span>.
          Each minted batch emits an event binding it to the exact attestation root it was allowed
          against.
        </p>
        <dl className="fields">
          <dt>Gate contract</dt>
          <dd className="mono">
            <a href={`${EXPLORER}/contract/${GATE_ID}`} target="_blank" rel="noreferrer">
              {GATE_ID}
            </a>
          </dd>
          <dt>Gates on (Solvent verifier)</dt>
          <dd className="mono">
            <a href={`${EXPLORER}/contract/${SOLVENT_ID}`} target="_blank" rel="noreferrer">
              {SOLVENT_ID}
            </a>
          </dd>
          <dt>Proven live — allow</dt>
          <dd className="mono">
            <a href={`${EXPLORER}/tx/${MINT_TX}`} target="_blank" rel="noreferrer">
              {MINT_TX.slice(0, 18)}…
            </a>{' '}
            — minted while solvent, bound to root 27616220c2…
          </dd>
          <dt>Proven live — block</dt>
          <dd className="mono">
            <a href={`${EXPLORER}/contract/${STRICT_GATE_ID}`} target="_blank" rel="noreferrer">
              {STRICT_GATE_ID.slice(0, 12)}…
            </a>{' '}
            — a strict variant (60s freshness) reverts <span>mint</span> with{' '}
            <span>StaleAttestation</span> (Error #4)
          </dd>
        </dl>
        <div className="note">
          <strong>Both directions, on-chain.</strong> The permissive gate minted because the latest
          attestation is solvent; the strict gate refuses because that attestation is older than its
          freshness window. The proof is not advisory — it decides, on Stellar.
        </div>
      </section>

      <IssuerWallet gateId={GATE_ID} explorer={EXPLORER} />

      <section className="card">
        <div className="card-head">
          <h2>Run it yourself (CLI)</h2>
          <span className="label">Testnet</span>
        </div>
        <p className="muted lede">
          Prefer the command line? The same gate, via the <span className="mono">stellar</span> CLI.
          The verdict comes from the chain reading Solvent’s attestation, not from this page.
        </p>
        <div className="label" style={{ marginBottom: 8 }}>
          Read the gated supply
        </div>
        <pre
          className="mono"
          style={{
            margin: 0,
            padding: '12px 14px',
            borderRadius: 4,
            border: '1px solid var(--border)',
            background: 'var(--surface-lowest)',
            fontSize: 12,
            overflowX: 'auto',
            whiteSpace: 'pre',
          }}
        >
          {`stellar contract invoke --network testnet \\
  --source-account YOUR_STELLAR_ACCOUNT --send no \\
  --id ${GATE_ID} -- total_minted`}
        </pre>
        <div className="label" style={{ marginTop: 16, marginBottom: 8 }}>
          Attempt a gated mint (succeeds only while solvent)
        </div>
        <pre
          className="mono"
          style={{
            margin: 0,
            padding: '12px 14px',
            borderRadius: 4,
            border: '1px solid var(--border)',
            background: 'var(--surface-lowest)',
            fontSize: 12,
            overflowX: 'auto',
            whiteSpace: 'pre',
          }}
        >
          {`stellar contract invoke --network testnet \\
  --source-account YOUR_STELLAR_ACCOUNT --send yes \\
  --id ${GATE_ID} -- mint --to YOUR_STELLAR_ACCOUNT --amount 1000`}
        </pre>
        <div className="note" style={{ marginTop: 16 }}>
          <strong>Why this matters.</strong> Proof-of-reserves usually ends at a report. Here the
          attestation is a live on-chain control: an issuer integrating this gate cannot mint units
          its reserves don’t provably cover. The gate is an example — the pattern is that any Soroban
          contract can condition real value movement on Solvent’s <span className="mono">latest()</span>.
        </div>
      </section>
    </>
  );
}
