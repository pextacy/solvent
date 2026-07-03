import type { Metadata } from 'next';
import ReservesPanel from '../components/ReservesPanel';
import ReserveAudit from '../components/ReserveAudit';

export const metadata: Metadata = {
  title: 'Reserves',
  description:
    'Live reserve balances read from real Stellar testnet accounts at a fixed ledger sequence, with the per-account breakdown and history.',
};

export default function ReservesPage() {
  return (
    <>
      <header className="hero compact" id="overview">
        <h1>
          Live <span className="accent">reserves</span>
        </h1>
        <p>
          The reserve side of the proof: real balances read live from Stellar testnet accounts at a
          fixed ledger sequence — never an asserted number. See the total, the exact accounts behind
          it, and how the backing has moved over time.
        </p>
      </header>
      <ReservesPanel />
      <ReserveAudit />
    </>
  );
}
