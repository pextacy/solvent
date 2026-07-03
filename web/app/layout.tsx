import type { Metadata, Viewport } from 'next';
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
  title: {
    default: 'Solvent — Proof of Solvency',
    template: '%s · Solvent',
  },
  description:
    'Zero-knowledge proof of solvency on Stellar. View the latest attestation and verify your own balance is in the proven set.',
  applicationName: 'Solvent',
  robots: { index: true, follow: true },
};

export const viewport: Viewport = {
  themeColor: '#111317',
  width: 'device-width',
  initialScale: 1,
};

const REPO_URL = 'https://github.com/pextacy/solvent';

// The six inner pages collapse into two labelled dropdowns of three, so the bar
// stays a short, left-aligned row: Overview · Transparency ▾ · Developers ▾ · Docs.
const NAV_GROUPS = [
  {
    label: 'Transparency',
    items: [
      { href: '/attestations', label: 'Attestations' },
      { href: '/reserves', label: 'Reserves' },
      { href: '/verify', label: 'Verify' },
    ],
  },
  {
    label: 'Developers',
    items: [
      { href: '/integrate', label: 'Integrate' },
      { href: '/issuer', label: 'Issuer gate' },
      { href: '/operator', label: 'Operator' },
    ],
  },
];

export default function RootLayout({ children }: { children: React.ReactNode }) {
  return (
    <html lang="en" className={`${sora.variable} ${geistMono.variable}`}>
      <body>
        <nav className="topnav">
          <div className="topnav-left">
            <a className="brand" href="/#overview">
              <span className="brand-mark" aria-hidden />
              Solvent
            </a>
            <div className="topnav-links">
              <a href="/">Overview</a>
              {NAV_GROUPS.map((group) => (
                <div className="nav-group" key={group.label}>
                  <button type="button" className="nav-group-label">
                    {group.label}
                    <span className="nav-caret" aria-hidden>
                      ▾
                    </span>
                  </button>
                  <div className="nav-menu">
                    {group.items.map((item) => (
                      <a key={item.href} href={item.href}>
                        {item.label}
                      </a>
                    ))}
                  </div>
                </div>
              ))}
              <a href="/docs">Docs</a>
            </div>
          </div>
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
            <a href={REPO_URL} target="_blank" rel="noreferrer">
              GitHub
            </a>
          </div>
        </footer>
      </body>
    </html>
  );
}
