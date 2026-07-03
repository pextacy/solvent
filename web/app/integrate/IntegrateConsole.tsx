'use client';

import { useEffect, useState } from 'react';

// Interactive explorer for Solvent's public, read-only API — the integration
// surface. Each row documents a real backend endpoint and runs it live (through
// this app's same-origin proxy) so an integrator can see the exact response shape
// before wiring it in. Everything returned is real on-chain-mirrored data.

type Endpoint = {
  method: string;
  // Backend path, shown for documentation (slug filled in once known).
  backendPath: (slug: string) => string;
  // Same-origin proxy this app calls to run it.
  proxy: string;
  desc: string;
  svg?: boolean;
};

const ENDPOINTS: Endpoint[] = [
  {
    method: 'GET',
    backendPath: (s) => `/v1/custodians/${s}/transparency`,
    proxy: '/api/transparency',
    desc: 'Consolidated transparency report: solvency verdict, reserves, freshness, how to re-verify.',
  },
  {
    method: 'GET',
    backendPath: (s) => `/v1/custodians/${s}/alerts`,
    proxy: '/api/alerts',
    desc: 'Derived coverage-monitoring signals (insolvent, stale, reserves moved).',
  },
  {
    method: 'GET',
    backendPath: (s) => `/v1/custodians/${s}/reserves/audit`,
    proxy: '/api/reserves-audit',
    desc: 'Reserve accounts with direct Horizon URLs to re-read, plus the bound reserve sequence.',
  },
  {
    method: 'GET',
    backendPath: (s) => `/v1/custodians/${s}/attestations/latest`,
    proxy: '/api/attestation',
    desc: 'Latest attestation plus pinned contract integrity (verifier + guest image id).',
  },
  {
    method: 'GET',
    backendPath: (s) => `/v1/custodians/${s}/badge.svg`,
    proxy: '/api/badge',
    desc: 'Embeddable solvency badge (SVG), backed by the latest attestation.',
    svg: true,
  },
];

function Row({ ep, slug }: { ep: Endpoint; slug: string | null }) {
  const [open, setOpen] = useState(false);
  const [body, setBody] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);

  async function run() {
    setLoading(true);
    setOpen(true);
    try {
      const res = await fetch(ep.proxy, { cache: 'no-store' });
      if (ep.svg) {
        setBody(await res.text());
      } else {
        const json = await res.json();
        setBody(JSON.stringify(json, null, 2));
      }
    } catch (e) {
      setBody(`// request failed: ${e instanceof Error ? e.message : String(e)}`);
    } finally {
      setLoading(false);
    }
  }

  return (
    <div className="result-box" style={{ display: 'grid', gap: 10 }}>
      <div style={{ display: 'flex', alignItems: 'baseline', gap: 12, flexWrap: 'wrap' }}>
        <span className="badge ok">{ep.method}</span>
        <code className="mono" style={{ fontSize: 13 }}>
          {slug ? ep.backendPath(slug) : ep.backendPath(':slug')}
        </code>
        <button
          type="button"
          className="btn"
          onClick={run}
          disabled={loading}
          style={{ marginLeft: 'auto' }}
        >
          {loading ? 'Running…' : 'Run'}
        </button>
      </div>
      <span className="muted" style={{ fontSize: 13 }}>
        {ep.desc}
      </span>
      {open && body !== null && (
        <pre
          className="mono"
          style={{
            margin: 0,
            padding: '12px 14px',
            borderRadius: 4,
            border: '1px solid var(--border)',
            background: 'var(--surface-lowest)',
            fontSize: 12,
            maxHeight: 320,
            overflow: 'auto',
            whiteSpace: 'pre-wrap',
            wordBreak: 'break-word',
          }}
        >
          {body}
        </pre>
      )}
    </div>
  );
}

export default function IntegrateConsole() {
  const [slug, setSlug] = useState<string | null>(null);

  useEffect(() => {
    let alive = true;
    fetch('/api/meta', { cache: 'no-store' })
      .then((r) => r.json())
      .then((j) => {
        if (alive) setSlug(typeof j.slug === 'string' ? j.slug : null);
      })
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, []);

  return (
    <section className="card" id="api">
      <div className="card-head">
        <h2>Public API</h2>
        <span className="label">Read-only · live</span>
      </div>
      <p className="muted lede">
        Solvent is built to be consumed, not just viewed. These read-only endpoints expose the
        solvency verdict, the reserve side, and monitoring — every response is real on-chain-mirrored
        data. Run any of them live below; the path shown is the backend route an integrator calls.
      </p>
      <div style={{ display: 'grid', gap: 12 }}>
        {ENDPOINTS.map((ep) => (
          <Row key={ep.proxy} ep={ep} slug={slug} />
        ))}
      </div>
      <div className="note" style={{ marginTop: 16 }}>
        Inclusion is a <span className="mono">POST /v1/custodians/{slug ?? ':slug'}/inclusion</span>{' '}
        (customer id + balance) — try it on the <a href="/verify">Verify</a> page, which returns a
        self-verifiable proof receipt.
      </div>
    </section>
  );
}
