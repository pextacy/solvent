import CoverageBanner from './components/CoverageBanner';
import CoverageSummary from './components/CoverageSummary';
import Differentiator from './components/Differentiator';
import SolvencyBadge from './components/SolvencyBadge';
import SolvencySla from './components/SolvencySla';

const PIPELINE = [
  {
    title: 'Merkle-sum tree',
    body:
      'The customer ledger is committed into a Poseidon2 Merkle-sum tree: each leaf is one balance, each node carries the sum of its subtree, so the root binds both the whole set and the total liability L.',
  },
  {
    title: 'Live reserve binding',
    body:
      'Reserves R are read live from real Stellar testnet accounts at a fixed ledger sequence — never an asserted number.',
  },
  {
    title: 'Zero-knowledge proof (STARK)',
    body:
      'A RISC Zero program proves off-chain that every balance is non-negative and that R ≥ L, while keeping the balances, L, and R private.',
  },
  {
    title: 'Stellar attestation',
    body:
      'A Soroban contract verifies the proof on-chain and writes the attestation: status, time, commitment root, prover, and the reserve ledger sequence.',
    final: true,
  },
];

export default function Home() {
  return (
    <>
      <header className="hero" id="overview">
        <h1>
          Proof of <span className="accent">solvency</span>, on Stellar.
        </h1>
        <p>
          A custodian proves on-chain that reserves cover every customer balance — that total
          reserves R are at least total liabilities L — without revealing any individual balance,
          the total liability, or the total reserve.
        </p>
      </header>

      <section className="card">
        <div className="card-head">
          <h2>Verification pipeline</h2>
          <span className="label">End to end</span>
        </div>
        <div className="pipeline">
          {PIPELINE.map((step, i) => (
            <div className={`step${step.final ? ' final' : ''}`} key={step.title}>
              <div className="num">{i + 1}</div>
              <div>
                <h3>{step.title}</h3>
                <p>{step.body}</p>
              </div>
            </div>
          ))}
        </div>
        <div className="note" style={{ marginTop: 22 }}>
          <strong>Real vs. generated.</strong> The reserve balances, the contract, the proofs, and
          the inclusion checks are <strong>real</strong> on Stellar testnet. The customer ledger is{' '}
          <strong>generated</strong> (a deterministic, seeded set — not real customers); the
          database holds only that generated ledger and derivations of real on-chain artifacts. The
          contract is always the source of truth.
        </div>
      </section>

      <CoverageBanner />

      <CoverageSummary />

      <SolvencySla />

      <Differentiator />

      <SolvencyBadge />
    </>
  );
}
