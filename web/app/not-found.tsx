import Link from 'next/link';

export default function NotFound() {
  return (
    <section className="card" style={{ textAlign: 'center', padding: '48px 24px' }}>
      <div className="label" style={{ justifyContent: 'center', marginBottom: 12 }}>
        Error 404
      </div>
      <h2 style={{ fontSize: 28, margin: '0 0 10px' }}>Page not found</h2>
      <p className="muted" style={{ maxWidth: 440, margin: '0 auto 22px' }}>
        That route does not exist. Head back to the attestation dashboard to view the latest
        on-chain solvency proof and verify your inclusion.
      </p>
      <Link className="primary" href="/" style={{ display: 'inline-block', textDecoration: 'none' }}>
        Back to dashboard
      </Link>
    </section>
  );
}
