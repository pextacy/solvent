'use client';

import { useEffect, useState } from 'react';

// Live coverage-monitoring banner. Polls the backend's derived alert signals and
// shows the worst current state. Every signal is computed from real on-chain
// mirrored state (latest attestation + reserve snapshots) — never synthetic. A
// clean state is shown honestly as "monitoring", not hidden.

type Alert = { severity: 'info' | 'warning' | 'critical'; code: string; message: string };
type Alerts = { status: 'ok' | 'warning' | 'critical'; attestationAgeSeconds: number | null; alerts: Alert[] };

type View = { kind: 'loading' } | { kind: 'error' } | { kind: 'data'; data: Alerts };

function badgeClass(status: string): string {
  if (status === 'critical') return 'badge bad';
  if (status === 'warning') return 'badge warn';
  return 'badge ok';
}

function ageLabel(seconds: number | null): string | null {
  if (seconds === null) return null;
  const days = Math.floor(seconds / 86_400);
  const hours = Math.floor((seconds % 86_400) / 3_600);
  if (days > 0) return `${days}d ${hours}h ago`;
  if (hours > 0) return `${hours}h ago`;
  return `${Math.floor(seconds / 60)}m ago`;
}

export default function CoverageBanner() {
  const [view, setView] = useState<View>({ kind: 'loading' });

  useEffect(() => {
    let alive = true;
    const load = async () => {
      try {
        const res = await fetch('/api/alerts', { cache: 'no-store' });
        const json = await res.json();
        if (!alive) return;
        if (!res.ok) {
          setView({ kind: 'error' });
          return;
        }
        setView({ kind: 'data', data: json as Alerts });
      } catch {
        if (alive) setView({ kind: 'error' });
      }
    };
    load();
    // Light polling so the banner reflects monitoring, not a one-shot read.
    const t = setInterval(load, 30_000);
    return () => {
      alive = false;
      clearInterval(t);
    };
  }, []);

  if (view.kind === 'loading' || view.kind === 'error') return null;

  const { status, alerts, attestationAgeSeconds } = view.data;
  const headline =
    status === 'ok'
      ? 'Reserves monitored — no coverage alerts'
      : status === 'warning'
        ? 'Coverage monitoring: attention'
        : 'Coverage monitoring: critical';
  const age = ageLabel(attestationAgeSeconds);

  return (
    <section className="card" id="monitoring">
      <div className="card-head">
        <h2>Coverage monitoring</h2>
        <span className={badgeClass(status)}>{status.toUpperCase()}</span>
      </div>
      <p className="muted lede">
        {headline}
        {age ? <> · latest proof {age}</> : null}. Signals are derived live from the on-chain
        attestation and reserve snapshots, and refresh automatically.
      </p>
      {alerts.length === 0 ? (
        <div className="result-box ok">
          No alerts. The latest attestation is solvent and the backing is consistent.
        </div>
      ) : (
        <ul style={{ listStyle: 'none', padding: 0, margin: 0, display: 'grid', gap: 8 }}>
          {alerts.map((a) => (
            <li
              key={a.code}
              className={`result-box ${a.severity === 'critical' ? 'bad' : a.severity === 'warning' ? 'warn' : ''}`}
            >
              <span className={badgeClass(a.severity === 'info' ? 'ok' : a.severity)} style={{ marginRight: 8 }}>
                {a.severity}
              </span>
              {a.message}
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
