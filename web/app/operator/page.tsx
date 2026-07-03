import type { Metadata } from 'next';
import OperatorConsole from './OperatorConsole';

export const metadata: Metadata = {
  title: 'Operator console',
  description:
    'Manage reserve accounts, ledgers, proof runs, scheduling, and custodians on the Solvent backend.',
  robots: { index: false, follow: false },
};

export default function OperatorPage() {
  return <OperatorConsole />;
}
