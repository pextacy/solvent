'use client';

import { useEffect, useState } from 'react';

// Mounts the real embeddable widget (the same /widget.js any third party would
// include) and shows the copy-paste embed snippet for this deployment. The widget
// reads the public, CORS-enabled transparency endpoint — so what renders here is
// exactly what an integrator gets on their own site.
export default function WidgetEmbed() {
  const [origin, setOrigin] = useState('');
  const [copied, setCopied] = useState(false);

  useEffect(() => {
    setOrigin(window.location.origin);
  }, []);

  useEffect(() => {
    const s = document.createElement('script');
    s.src = '/widget.js';
    s.setAttribute('data-target', 'solvent-widget-mount');
    s.setAttribute('data-base', window.location.origin);
    document.body.appendChild(s);
    return () => {
      s.remove();
    };
  }, []);

  const snippet = origin
    ? `<div id="solvent-widget"></div>\n<script src="${origin}/widget.js" data-base="${origin}" data-target="solvent-widget"></script>`
    : '';

  async function copy() {
    if (!snippet) return;
    try {
      await navigator.clipboard.writeText(snippet);
      setCopied(true);
      setTimeout(() => setCopied(false), 1500);
    } catch {
      setCopied(false);
    }
  }

  return (
    <section className="card" id="widget">
      <div className="card-head">
        <h2>Embeddable widget</h2>
        <span className="label">Drop-in</span>
      </div>
      <p className="muted lede">
        A dependency-free script any site can embed to show live, on-chain-backed solvency status. It
        reads the public, CORS-enabled API and links back to independent verification — below is the
        real widget, rendering live.
      </p>

      <div style={{ marginBottom: 18 }}>
        <div id="solvent-widget-mount" />
      </div>

      <div className="label" style={{ marginBottom: 8 }}>
        Embed code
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
      </div>
    </section>
  );
}
