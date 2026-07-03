import type { Metadata } from 'next';
import AttestationsPanel from '../components/AttestationsPanel';
import TransparencyTimeline from '../components/TransparencyTimeline';

export const metadata: Metadata = {
  title: 'Attestations',
  description:
    'Every solvency proof written on-chain for this custodian, plus the contract integrity that makes each one trustworthy.',
};

export default function AttestationsPage() {
  return (
    <>
      <header className="hero compact" id="overview">
        <h1>
          On-chain <span className="accent">attestations</span>
        </h1>
        <p>
          Each attestation is a solvency proof verified on-chain by the Soroban contract — the source
          of truth. Read the latest live, browse the full history, and confirm the contract pins the
          exact verifier and guest program a valid proof must come from.
        </p>
      </header>
      <AttestationsPanel />
      <TransparencyTimeline />
    </>
  );
}
