'use client';

import { useEffect, useState } from 'react';

// Public solvency track record — a verifiable trust score aggregated from the
// mirrored on-chain attestation history. Every number is a count or ratio over
// real attestations; the contract is the source of truth. Hidden until there is
// at least one attestation, so an empty history shows nothing rather than a
// misleading "0%".

type Sla = {
  totalAttestations: number;
  solventAttestations: number;
  insolventAttestations: number;
  solvencyRateBps: number;
  currentSolventStreak: number;
  longestSolventStreak: number;
  firstAttestationUnix: number | null;
  latestAttestationUnix: number | null;
  latestSolvent: boolean | null;
  latestAgeSeconds: number | null;
  fresh: boolean;
};

type View = { kind: 'loading' } | { kind: 'error' } | { kind: 'data'; data: Sla };

function ratePct(bps: number): string {
  // bps is an integer 0..=10000; render with up to two decimals, no trailing zeros.
  const pct = bps / 100;
  return `${pct.toFixed(2).replace(/\.?0+$/, '')}%`;
}

function ageLabel(seconds: number | null): string | null {
  if (seconds === null) return null;
  const days = Math.floor(seconds / 86_400);
  const hours = Math.floor((seconds % 86_400) / 3_600);
  if (days > 0) return `${days}d ${hours}h ago`;
  if (hours > 0) return `${hours}h ago`;
  return `${Math.floor(seconds / 60)}m ago`;
}

export default function SolvencySla() {
  const [view, setView] = useState<View>({ kind: 'loading' });

  useEffect(() => {
    let alive = true;
    const load = async () => {
      try {
        const res = await fetch('/api/sla', { cache: 'no-store' });
        const json = await res.json();
        if (!alive) return;
        if (!res.ok) {
          setView({ kind: 'error' });
          return;
        }
        setView({ kind: 'data', data: json as Sla });
      } catch {
        if (alive) setView({ kind: 'error' });
      }
    };
    load();
    const t = setInterval(load, 60_000);
    return () => {
      alive = false;
      clearInterval(t);
    };
  }, []);

  if (view.kind === 'loading' || view.kind === 'error') return null;
  const s = view.data;
  // Nothing proven yet: don't show a misleading score.
  if (s.totalAttestations === 0) return null;

  const age = ageLabel(s.latestAgeSeconds);

  return (
    <section className="card" id="track-record">
      <div className="card-head">
        <h2>Solvency track record</h2>
        <span className={`badge ${s.fresh && s.latestSolvent ? 'ok' : s.latestSolvent ? 'warn' : 'bad'}`}>
          {ratePct(s.solvencyRateBps)} solvent
        </span>
      </div>
      <p className="muted lede">
        Aggregated from this custodian&apos;s on-chain attestation history — the contract is the
        source of truth, this only counts over real proofs. A counterparty can read the same history
        and reproduce every number here.
      </p>
      <dl className="fields">
        <dt>Attestations</dt>
        <dd>{s.totalAttestations.toLocaleString('en-US')}</dd>
        <dt>Proven solvent</dt>
        <dd>
          {s.solventAttestations.toLocaleString('en-US')} of {s.totalAttestations.toLocaleString('en-US')}{' '}
          ({ratePct(s.solvencyRateBps)})
        </dd>
        <dt>Current streak</dt>
        <dd>{s.currentSolventStreak.toLocaleString('en-US')} consecutive solvent</dd>
        <dt>Longest streak</dt>
        <dd>{s.longestSolventStreak.toLocaleString('en-US')} consecutive solvent</dd>
        <dt>Latest proof</dt>
        <dd>
          {s.latestSolvent === null ? (
            '—'
          ) : s.latestSolvent ? (
            <span className="badge ok">✓ solvent</span>
          ) : (
            <span className="badge bad">✕ insolvent</span>
          )}
          {age ? <span className="muted"> · {age}</span> : null}
          {!s.fresh ? <span className="badge warn" style={{ marginLeft: 8 }}>stale</span> : null}
        </dd>
      </dl>
    </section>
  );
}
