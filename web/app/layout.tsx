import type { Metadata } from 'next';
import './globals.css';

export const metadata: Metadata = {
  title: 'Solvent — Proof of Solvency',
  description:
    'Zero-knowledge proof of solvency on Stellar. View the latest attestation and verify your own balance is in the proven set.',
};

export default function RootLayout({ children }: { children: React.ReactNode }) {
  return (
    <html lang="en">
      <body>
        <header className="site">
          <h1>Solvent</h1>
          <p>Zero-knowledge proof of solvency on Stellar testnet.</p>
        </header>
        <main>{children}</main>
      </body>
    </html>
  );
}
