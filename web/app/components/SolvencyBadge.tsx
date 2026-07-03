'use client';

import { useEffect, useState } from 'react';

// The embeddable proof surface. Shows the live solvency badge (served same-origin
// by /api/badge, which proxies the backend's DB-only badge.svg) and the exact HTML
// to embed it elsewhere. The badge is backed by a real on-chain attestation — the
// trust signal a custodian can drop into a README or site, not a self-attested logo.
export default function SolvencyBadge() {
  const [origin, setOrigin] = useState('');
  const [copied, setCopied] = useState(false);
  const [copiedSla, setCopiedSla] = useState(false);
  const [reportError, setReportError] = useState<string | null>(null);

  // Compute the absolute origin on the client so the embed snippet is a real,
  // working URL for this deployment (it must be absolute to work off-site).
  useEffect(() => {
    setOrigin(window.location.origin);
  }, []);

  const snippet = origin
    ? `<a href="${origin}/verify"><img src="${origin}/api/badge" alt="Solvent — proof of solvency" height="20"></a>`
    : '';
  const slaSnippet = origin
    ? `<a href="${origin}/#track-record"><img src="${origin}/api/sla-badge" alt="Solvent — solvency track record" height="20"></a>`
    : '';

  async function copy() {
    if (!snippet) return;
    try {
      await navigator.clipboard.writeText(snippet);
      setCopied(true);
      setTimeout(() => setCopied(false), 1500);
    } catch {
      // Clipboard can be blocked (permissions, insecure context). Selecting the
      // text below is the fallback; surface nothing fake.
      setCopied(false);
    }
  }

  async function copySla() {
    if (!slaSnippet) return;
    try {
      await navigator.clipboard.writeText(slaSnippet);
      setCopiedSla(true);
      setTimeout(() => setCopiedSla(false), 1500);
    } catch {
      setCopiedSla(false);
    }
  }

  // Fetch the consolidated transparency report and download it as JSON — the
  // current solvency verdict, the reserve side with Horizon links, freshness, and
  // an honest disclaimer, in one artifact anyone can re-verify against the chain.
  async function downloadReport() {
    setReportError(null);
    try {
      const res = await fetch('/api/transparency', { cache: 'no-store' });
      const json = await res.json();
      if (!res.ok) throw new Error(json.error ?? `request failed (${res.status})`);
      const blob = new Blob([JSON.stringify(json, null, 2)], { type: 'application/json' });
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      a.href = url;
      a.download = `solvent-transparency-${json.custodian ?? 'report'}.json`;
      document.body.appendChild(a);
      a.click();
      a.remove();
      URL.revokeObjectURL(url);
    } catch (e) {
      setReportError(e instanceof Error ? e.message : String(e));
    }
  }

  return (
    <section className="card" id="badge">
      <div className="card-head">
        <h2>Embeddable proof</h2>
        <span className="label">Live badge</span>
      </div>
      <p className="muted lede">
        A live solvency badge, backed by the latest on-chain attestation — not a self-attested
        logo. Embed it in a README or site; it turns green only while the contract holds a
        covered attestation.
      </p>

      <div
        style={{
          display: 'flex',
          alignItems: 'center',
          gap: 14,
          flexWrap: 'wrap',
          marginTop: 4,
          marginBottom: 18,
        }}
      >
        {/* eslint-disable-next-line @next/next/no-img-element */}
        <img src="/api/badge" alt="Live Solvent solvency badge" height={20} />
        <span className="muted" style={{ fontSize: 12 }}>
          updates from <span className="mono">/api/badge</span>
        </span>
      </div>

      <p className="muted lede">
        A second badge shows the live <strong>solvency track record</strong> — the proven-solvent
        rate and current streak over the whole on-chain attestation history. A counterparty can
        reproduce both numbers from the chain.
      </p>
      <div
        style={{
          display: 'flex',
          alignItems: 'center',
          gap: 14,
          flexWrap: 'wrap',
          marginTop: 4,
          marginBottom: 18,
        }}
      >
        {/* eslint-disable-next-line @next/next/no-img-element */}
        <img src="/api/sla-badge" alt="Live Solvent solvency track-record badge" height={20} />
        <span className="muted" style={{ fontSize: 12 }}>
          updates from <span className="mono">/api/sla-badge</span>
        </span>
      </div>

      <div className="label" style={{ marginBottom: 8 }}>
        Embed the track-record badge
      </div>
      <pre
        className="mono"
        style={{
          margin: 0,
          marginBottom: 18,
          padding: '12px 14px',
          borderRadius: 4,
          border: '1px solid var(--border)',
          background: 'var(--surface-lowest)',
          fontSize: 12,
          overflowX: 'auto',
          whiteSpace: 'pre-wrap',
          wordBreak: 'break-all',
        }}
      >
        {slaSnippet || 'Resolving this deployment’s URL…'}
      </pre>
      <div className="btn-row" style={{ marginBottom: 4 }}>
        <button type="button" className="btn" onClick={copySla} disabled={!slaSnippet}>
          {copiedSla ? 'Copied' : 'Copy track-record embed'}
        </button>
      </div>

      <div className="label" style={{ marginBottom: 8 }}>
        Embed this badge
      </div>
      <pre
        className="mono"
        style={{
          margin: 0,
          padding: '12px 14px',
          borderRadius: 4,
          border: '1px solid var(--border)',
          background: 'var(--surface-lowest)',
          fontSize: 12,
          overflowX: 'auto',
          whiteSpace: 'pre-wrap',
          wordBreak: 'break-all',
        }}
      >
        {snippet || 'Resolving this deployment’s URL…'}
      </pre>
      <div className="btn-row" style={{ marginTop: 12 }}>
        <button type="button" className="btn" onClick={copy} disabled={!snippet}>
          {copied ? 'Copied' : 'Copy embed code'}
        </button>
        <button type="button" className="btn" onClick={downloadReport}>
          Download transparency report
        </button>
        <span className="muted" style={{ fontSize: 12 }}>
          One JSON artifact: solvency verdict, reserves, freshness, and how to re-verify on-chain.
        </span>
      </div>
      {reportError && (
        <div className="result-box bad" style={{ marginTop: 12 }}>
          Could not build the report: {reportError}
        </div>
      )}
    </section>
  );
}
