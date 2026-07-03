import Link from 'next/link';

// What Solvent proves that a typical Merkle-tree proof-of-reserves does not. The
// comparison is deliberately honest: the reserve figure R is host-attested and
// publicly auditable, NOT proven in-circuit, and that is stated as such. The
// contrast is with the common exchange-style Merkle-tree PoR, not with every ZK
// design. Each Solvent claim links to the live surface that demonstrates it.

type Row = {
  property: string;
  solvent: string;
  // Optional live surface that backs the Solvent claim.
  href?: string;
  // Whether Solvent fully proves this (✓) or makes it auditable but not proven (~).
  solventMark: 'yes' | 'partial';
  typical: string;
  typicalMark: 'no' | 'partial';
};

const ROWS: Row[] = [
  {
    property: 'Non-negative balances',
    solvent: 'Enforced in zero-knowledge — a negative leaf blocks the proof entirely',
    solventMark: 'yes',
    typical: 'Not proven; an account with a negative balance can hide liabilities without a trusted auditor',
    typicalMark: 'no',
  },
  {
    property: 'Individual balances',
    solvent: 'Private — only your own inclusion is revealed, and only to you',
    href: '/verify',
    solventMark: 'yes',
    typical: 'Often leaks structure; some schemes publish balances outright',
    typicalMark: 'partial',
  },
  {
    property: 'Verification',
    solvent: 'The proof is verified on-chain by a Soroban contract — the source of truth',
    href: '/attestations',
    solventMark: 'yes',
    typical: 'Usually off-chain or self-published, taken on the operator’s word',
    typicalMark: 'partial',
  },
  {
    property: 'Customer inclusion',
    solvent: 'Checked on-chain against the attested root; a wrong balance returns a real false',
    href: '/verify',
    solventMark: 'yes',
    typical: 'A Merkle path checked off-chain, against a published snapshot',
    typicalMark: 'partial',
  },
  {
    property: 'Liability total (L)',
    solvent: 'Proven equal to the sum of committed balances, kept private',
    solventMark: 'yes',
    typical: 'Asserted by the operator',
    typicalMark: 'no',
  },
  {
    property: 'Reserve figure (R)',
    solvent: 'Host-attested, bound to a ledger sequence, and publicly re-readable account by account',
    href: '/reserves',
    solventMark: 'partial',
    typical: 'A self-attested snapshot',
    typicalMark: 'no',
  },
];

function Mark({ kind }: { kind: 'yes' | 'partial' | 'no' }) {
  if (kind === 'yes') return <span className="badge ok">Proven</span>;
  if (kind === 'partial') return <span className="badge warn">Auditable</span>;
  return <span className="badge bad">No</span>;
}

export default function Differentiator() {
  return (
    <section className="card" id="compare">
      <div className="card-head">
        <h2>What this proves that ordinary proof-of-reserves doesn’t</h2>
        <span className="label">Why it matters</span>
      </div>
      <p className="muted lede">
        The well-known gap in exchange-style Merkle-tree proof-of-reserves is that it does not prove
        balances are non-negative or that the math is honest — it needs a trusted auditor. Solvent
        closes that in zero-knowledge, on-chain. The comparison below is honest about the one part
        that is auditable rather than proven: the reserve figure.
      </p>

      <table className="history">
        <thead>
          <tr>
            <th>Property</th>
            <th>Solvent</th>
            <th>Typical Merkle-tree PoR</th>
          </tr>
        </thead>
        <tbody>
          {ROWS.map((r) => (
            <tr key={r.property}>
              <th scope="row" style={{ textAlign: 'left', fontWeight: 600 }}>
                {r.property}
              </th>
              <td>
                <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                  <Mark kind={r.solventMark} />
                  <span>
                    {r.solvent}
                    {r.href ? (
                      <>
                        {' '}
                        <Link href={r.href}>See it →</Link>
                      </>
                    ) : null}
                  </span>
                </div>
              </td>
              <td>
                <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                  <Mark kind={r.typicalMark} />
                  <span className="muted">{r.typical}</span>
                </div>
              </td>
            </tr>
          ))}
        </tbody>
      </table>

      <div className="note" style={{ marginTop: 16 }}>
        <strong>Honest framing.</strong> Solvent proves non-negativity, sum-consistency (so L is the
        true total), and coverage (R ≥ L) in zero-knowledge, and verifies it on-chain. It does{' '}
        <strong>not</strong> prove that R equals real on-chain reserves — R is a host-attested input,
        made checkable by binding the reserve ledger sequence so anyone can{' '}
        <Link href="/reserves#audit">re-read the accounts</Link>. In-circuit reserve binding is
        documented future work, not a claim made here.
      </div>
    </section>
  );
}
