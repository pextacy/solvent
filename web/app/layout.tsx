import type { Metadata } from 'next';
import { Sora, Geist_Mono } from 'next/font/google';
import './globals.css';

const sora = Sora({
  subsets: ['latin'],
  weight: ['400', '500', '600', '700', '800'],
  variable: '--font-sora',
  display: 'swap',
});

const geistMono = Geist_Mono({
  subsets: ['latin'],
  weight: ['400', '500', '600'],
  variable: '--font-mono',
  display: 'swap',
});

export const metadata: Metadata = {
  title: 'Solvent — Proof of Solvency',
  description:
    'Zero-knowledge proof of solvency on Stellar. View the latest attestation and verify your own balance is in the proven set.',
};

const NAV = [
  { href: '#overview', label: 'Dashboard' },
  { href: '#inclusion', label: 'Verify Inclusion' },
  { href: '#history', label: 'History' },
  { href: '#overview', label: 'Documentation' },
];

export default function RootLayout({ children }: { children: React.ReactNode }) {
  return (
    <html lang="en" className={`${sora.variable} ${geistMono.variable}`}>
      <body>
        <nav className="topnav">
          <div className="topnav-left">
            <a className="brand" href="#overview">
              <span className="brand-mark" aria-hidden />
              Solvent
            </a>
            <div className="topnav-links">
              {NAV.map((item, i) => (
                <a key={`${item.label}-${i}`} href={item.href}>
                  {item.label}
                </a>
              ))}
            </div>
          </div>
          <span className="net-pill">
            <span className="net-dot" aria-hidden />
            Stellar Testnet
          </span>
        </nav>

        <main>{children}</main>

        <footer className="site-footer">
          <div className="brand footer-brand">
            <span className="brand-mark" aria-hidden />
            Solvent
          </div>
          <div className="footer-note">Zero-knowledge proof of solvency · ZK-STARK secured on Stellar testnet.</div>
          <div className="footer-links">
            <a href="https://stellar.expert/explorer/testnet" target="_blank" rel="noreferrer">
              Stellar Explorer
            </a>
            <a href="https://github.com" target="_blank" rel="noreferrer">
              GitHub
            </a>
          </div>
        </footer>
      </body>
    </html>
  );
}
