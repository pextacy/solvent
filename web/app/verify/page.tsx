import type { Metadata } from 'next';
import InclusionCheck from '../components/InclusionCheck';

export const metadata: Metadata = {
  title: 'Verify inclusion',
  description:
    'Check that a specific customer balance is in the proven set, recomputed against the attested Merkle root on-chain.',
};

export default function VerifyPage() {
  return (
    <>
      <header className="hero compact" id="overview">
        <h1>
          Verify your <span className="accent">inclusion</span>
        </h1>
        <p>
          Solvency over the whole set is only meaningful if your balance is in it. Enter an
          identifier and balance; the contract recomputes the Merkle path against the attested root
          and returns the verdict — the chain decides, not this page.
        </p>
      </header>
      <InclusionCheck />
    </>
  );
}
