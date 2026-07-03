import type { Metadata } from 'next';

export const metadata: Metadata = {
  title: 'Documentation',
  description:
    'How to use Solvent: verify your own inclusion, consume the public API, gate a token on the proof, and operate a custodian.',
};

const REPO_URL = 'https://github.com/pextacy/solvent';
const EXPLORER = 'https://stellar.expert/explorer/testnet';
const SOLVENT_ID = 'CC6NJIWXWAZA3PJB3A76MLY6W7CNTBGYLWUZGYT754BYW3LWHUM4UCGQ';
const GATE_ID = 'CAM6U4TQ5NE67WQRRMJCT7EZZBNCQYIGFJIHN5W5SBWMFMOF2EXUWGEV';
const VERIFIER_ID = 'CDUKKEFHXSERU4BKO73EIG4FA7OUVD3NGD7K2XEQZ2775NH2BQF3CEEE';

// A monospace code block matching the pre styling used across the app.
function Code({ children }: { children: React.ReactNode }) {
  return (
    <pre
      className="mono"
      style={{
        margin: 0,
        padding: '12px 14px',
        borderRadius: 6,
        border: '1px solid var(--border)',
        background: 'var(--surface-lowest)',
        fontSize: 12.5,
        lineHeight: 1.6,
        overflowX: 'auto',
        whiteSpace: 'pre',
      }}
    >
      {children}
    </pre>
  );
}

// Minimal stroke icons, on-brand (single accent colour, no fills).
const iconProps = {
  width: 26,
  height: 26,
  viewBox: '0 0 24 24',
  fill: 'none',
  stroke: 'var(--primary)',
  strokeWidth: 1.6,
  strokeLinecap: 'round' as const,
  strokeLinejoin: 'round' as const,
};

const IconCustomer = () => (
  <svg {...iconProps} aria-hidden>
    <circle cx="12" cy="8" r="3.5" />
    <path d="M5 20c0-3.3 3.1-5.5 7-5.5s7 2.2 7 5.5" />
  </svg>
);
const IconApi = () => (
  <svg {...iconProps} aria-hidden>
    <path d="M8 7 3 12l5 5M16 7l5 5-5 5M13.5 4l-3 16" />
  </svg>
);
const IconGate = () => (
  <svg {...iconProps} aria-hidden>
    <path d="M12 3l7 3v5c0 4.4-3 7.6-7 9-4-1.4-7-4.6-7-9V6l7-3Z" />
    <path d="M9.2 12l2 2 3.6-3.8" />
  </svg>
);

const AUDIENCES = [
  {
    href: '#customers',
    icon: <IconCustomer />,
    title: 'For customers',
    body: 'Confirm your own balance is in the proven set, checked on-chain against the attested root.',
  },
  {
    href: '#integrators',
    icon: <IconApi />,
    title: 'For integrators',
    body: 'Read the solvency verdict, reserves, and monitoring over a public, read-only REST API.',
  },
  {
    href: '#issuers',
    icon: <IconGate />,
    title: 'For issuers',
    body: 'Condition real value movement — a mint — on a live, on-chain solvency attestation.',
  },
];

const GUARANTEES = [
  { value: 'R ≥ L', label: 'Reserves cover liabilities' },
  { value: 'L = Σ', label: 'Liability is the true sum of balances' },
  { value: '≥ 0', label: 'Every balance is non-negative' },
];

const VERIFY_STEPS = [
  {
    title: 'Enter your details',
    body: 'On the Verify page, type your customer identifier and balance. Nothing else — no login, no key.',
  },
  {
    title: 'The chain recomputes',
    body: 'The Soroban contract rebuilds your Merkle path with native Poseidon2 and compares it to the attested root. The verdict comes from the chain, not the page.',
  },
  {
    title: 'Your browser double-checks',
    body: 'The page independently recomputes the root in your browser from the receipt, with the same parameters — so you trust the math, not the server.',
  },
  {
    title: 'Download the receipt',
    body: 'A portable JSON with your Merkle path, the attested root, and the exact stellar command to re-verify the verdict on-chain yourself.',
    final: true,
  },
];

const ENDPOINTS = [
  { method: 'GET', path: '/v1/custodians/{slug}/transparency', desc: 'Solvency verdict, reserves, freshness, and how to re-verify — one consolidated report.' },
  { method: 'GET', path: '/v1/custodians/{slug}/attestations/latest', desc: 'The latest on-chain attestation plus pinned contract integrity (verifier + guest image id).' },
  { method: 'GET', path: '/v1/custodians/{slug}/reserves/audit', desc: 'Each reserve account with a Horizon URL to re-read it, and the bound reserve sequence.' },
  { method: 'GET', path: '/v1/custodians/{slug}/alerts', desc: 'Derived monitoring signals: insolvent, stale attestation, reserves moved.' },
  { method: 'GET', path: '/v1/custodians/{slug}/badge.svg', desc: 'An embeddable solvency badge (SVG), backed by the latest attestation.' },
  { method: 'POST', path: '/v1/custodians/{slug}/inclusion', desc: 'Body { customer_id, balance } → a self-verifiable inclusion receipt.' },
];

export default function DocsPage() {
  return (
    <>
      <header className="hero compact" id="overview">
        <h1>
          How to <span className="accent">use</span> Solvent
        </h1>
        <p>
          Solvent proves on-chain that a custodian&apos;s reserves cover every customer balance —
          without revealing any individual balance, the total liability, or the total reserve. Pick
          your path below.
        </p>
      </header>

      {/* Audience cards with icons */}
      <div className="link-grid">
        {AUDIENCES.map((a) => (
          <a className="link-card" href={a.href} key={a.href} style={{ display: 'grid', gap: 10 }}>
            <span
              style={{
                width: 46,
                height: 46,
                borderRadius: 12,
                display: 'inline-flex',
                alignItems: 'center',
                justifyContent: 'center',
                background: 'var(--primary-soft)',
                border: '1px solid var(--primary-line)',
              }}
            >
              {a.icon}
            </span>
            <h3>{a.title} →</h3>
            <p>{a.body}</p>
          </a>
        ))}
      </div>

      {/* What the proof guarantees — visual tiles */}
      <section className="card" id="what">
        <div className="card-head">
          <h2>What the proof guarantees</h2>
          <span className="label">The whole point</span>
        </div>
        <div className="stat-grid">
          {GUARANTEES.map((g) => (
            <div className="stat" key={g.value}>
              <div className="stat-value">{g.value}</div>
              <div className="stat-label">{g.label}</div>
            </div>
          ))}
        </div>
        <div className="note" style={{ marginTop: 18 }}>
          <strong>Honest about the edges.</strong> The zkVM cannot read Stellar, so R is a
          host-attested input — made auditable by binding the reserve ledger sequence into the
          attestation, so anyone can re-read the same accounts and reproduce it. The customer ledger
          here is generated (a seeded set), not real customers. The contract is always the source of
          truth.
        </div>
      </section>

      {/* Customers — visual numbered stepper */}
      <section className="card" id="customers">
        <div className="card-head">
          <h2>Verify your inclusion</h2>
          <span className="label">Customers · 4 steps</span>
        </div>
        <p className="muted lede">
          Coverage over the whole set only matters if your balance is in it. Here is the whole flow —
          try it on the <a href="/verify">Verify</a> page.
        </p>
        <div className="pipeline">
          {VERIFY_STEPS.map((s, i) => (
            <div className={`step${s.final ? ' final' : ''}`} key={s.title}>
              <div className="num">{i + 1}</div>
              <div>
                <h3>{s.title}</h3>
                <p>{s.body}</p>
              </div>
            </div>
          ))}
        </div>
      </section>

      {/* Integrators — endpoint cards */}
      <section className="card" id="integrators">
        <div className="card-head">
          <h2>Consume the public API</h2>
          <span className="label">Integrators · read-only</span>
        </div>
        <p className="muted lede">
          Every endpoint returns real on-chain-mirrored data. Try them live on the{' '}
          <a href="/integrate">Integrate</a> page; replace{' '}
          <span className="mono">&#123;slug&#125;</span> with your custodian slug.
        </p>
        <div style={{ display: 'grid', gap: 10, margin: '4px 0 18px' }}>
          {ENDPOINTS.map((e) => (
            <div
              key={e.path}
              className="result-box"
              style={{ display: 'flex', gap: 12, alignItems: 'baseline', flexWrap: 'wrap' }}
            >
              <span className={`badge ${e.method === 'POST' ? 'warn' : 'ok'}`}>{e.method}</span>
              <code className="mono" style={{ fontSize: 13 }}>
                {e.path}
              </code>
              <span className="muted" style={{ fontSize: 13, flexBasis: '100%' }}>
                {e.desc}
              </span>
            </div>
          ))}
        </div>
        <div className="label" style={{ marginBottom: 8 }}>
          Embed the live solvency badge anywhere
        </div>
        <Code>{`<img src="https://YOUR_HOST/v1/custodians/{slug}/badge.svg"
     alt="Proof of solvency" height="20" />`}</Code>
      </section>

      {/* Issuers — visual allow/block + CLI */}
      <section className="card" id="issuers">
        <div className="card-head">
          <h2>Gate a token on the proof</h2>
          <span className="label">Issuers · on the critical path</span>
        </div>
        <p className="muted lede">
          Proof-of-reserves usually ends at a report. Here the attestation is a live on-chain control:
          on every <span className="mono">mint</span>, the gate reads Solvent&apos;s{' '}
          <span className="mono">latest()</span> verdict and acts on it.
        </p>
        <div className="split" style={{ gap: 12, marginBottom: 16 }}>
          <div className="result-box ok">
            <strong>✓ Solvent &amp; fresh</strong>
            <div className="muted" style={{ fontSize: 13, marginTop: 4 }}>
              The mint goes through — value is created only when reserves provably cover it.
            </div>
          </div>
          <div className="result-box bad">
            <strong>✕ Insolvent · stale · missing</strong>
            <div className="muted" style={{ fontSize: 13, marginTop: 4 }}>
              The call reverts (<span className="mono">NotSolvent</span> /{' '}
              <span className="mono">StaleAttestation</span> / <span className="mono">NoAttestation</span>). No value is created.
            </div>
          </div>
        </div>
        <div className="label" style={{ marginBottom: 8 }}>
          Attempt a gated mint via the Stellar CLI (or use the <a href="/issuer">Issuer gate</a> page)
        </div>
        <Code>{`stellar contract invoke --network testnet \\
  --source-account YOUR_STELLAR_ACCOUNT --send yes \\
  --id ${GATE_ID} \\
  -- mint --to YOUR_STELLAR_ACCOUNT --amount 1000`}</Code>
        <div className="note" style={{ marginTop: 16 }}>
          The pattern generalizes: any Soroban contract can condition real value movement on
          Solvent&apos;s <span className="mono">latest()</span> verdict.
        </div>
      </section>

      {/* Operators */}
      <section className="card" id="operators">
        <div className="card-head">
          <h2>Operate a custodian</h2>
          <span className="label">Operators</span>
        </div>
        <p className="muted lede">
          The <a href="/operator">Operator console</a> drives the backend. Paste a per-custodian
          operator API key (held only in your browser tab, sent as a Bearer token) to manage reserve
          accounts, build and commit ledgers, trigger and schedule proof runs, and wire up signed
          webhook alerts on any solvency-status change.
        </p>
      </section>

      {/* On-chain artifacts */}
      <section className="card" id="onchain">
        <div className="card-head">
          <h2>On-chain artifacts</h2>
          <span className="label">Stellar testnet</span>
        </div>
        <p className="muted lede">
          Everything is live and independently verifiable — open any address in the explorer.
        </p>
        <dl className="fields">
          <dt>Solvent verifier contract</dt>
          <dd className="mono">
            <a href={`${EXPLORER}/contract/${SOLVENT_ID}`} target="_blank" rel="noreferrer">
              {SOLVENT_ID}
            </a>
          </dd>
          <dt>Example issuer gate</dt>
          <dd className="mono">
            <a href={`${EXPLORER}/contract/${GATE_ID}`} target="_blank" rel="noreferrer">
              {GATE_ID}
            </a>
          </dd>
          <dt>RISC Zero Groth16 verifier</dt>
          <dd className="mono">
            <a href={`${EXPLORER}/contract/${VERIFIER_ID}`} target="_blank" rel="noreferrer">
              {VERIFIER_ID}
            </a>
          </dd>
        </dl>
        <div className="note" style={{ marginTop: 16 }}>
          Full technical documentation — cryptographic design, contract interface, data formats, and
          security notes — lives in the{' '}
          <a href={REPO_URL} target="_blank" rel="noreferrer">
            GitHub repository
          </a>
          .
        </div>
      </section>
    </>
  );
}
