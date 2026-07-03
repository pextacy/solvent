'use client';

import { useSolventData, formatTimestamp, formatInstant, formatXlm, shortRoot } from './shared';

// A single, chronological transparency log that merges two real event streams:
// every on-chain solvency attestation and every reserve snapshot. Production
// proof-of-reserves is a process over time, not a single number — this is the
// audit trail of that process, assembled from the same backend-mirrored data the
// rest of the app reads. No event is synthetic.

type Event =
  | {
      kind: 'attestation';
      ts: number;
      onchainId: number;
      result: boolean;
      root: string;
      reserveSequence: number | string;
    }
  | { kind: 'reserve'; ts: number; sequence: number; totalStroops: string };

export default function TransparencyTimeline() {
  const view = useSolventData();

  if (view.kind === 'loading') {
    return (
      <section className="card">
        <div className="muted" style={{ padding: '8px 0' }}>
          Loading the transparency log…
        </div>
      </section>
    );
  }
  if (view.kind === 'error') {
    return (
      <section className="card">
        <div className="result-box bad">Could not load the transparency log: {view.message}</div>
      </section>
    );
  }

  const { history, reserveHistory } = view.data;

  const events: Event[] = [
    ...history.map(
      (a): Event => ({
        kind: 'attestation',
        ts: Number(a.timestamp),
        onchainId: a.onchainId,
        result: a.result,
        root: a.root,
        reserveSequence: a.reserve_sequence,
      }),
    ),
    ...reserveHistory.map(
      (s): Event => ({
        kind: 'reserve',
        ts: s.takenAt ? Math.floor(Date.parse(s.takenAt) / 1000) : 0,
        sequence: s.sequence,
        totalStroops: s.totalStroops,
      }),
    ),
  ].sort((a, b) => b.ts - a.ts);

  return (
    <section className="card" id="log">
      <div className="card-head">
        <h2>Transparency log</h2>
        <span className="label">{events.length} events</span>
      </div>
      <p className="muted lede">
        Every solvency attestation and every reserve snapshot, newest first — the audit trail of
        proof-of-reserves as an ongoing process. Each entry is real on-chain or live-read data.
      </p>

      {events.length === 0 ? (
        <div className="muted">No events yet.</div>
      ) : (
        <ul style={{ listStyle: 'none', padding: 0, margin: 0, display: 'grid', gap: 10 }}>
          {events.map((e, i) => (
            <li
              key={`${e.kind}-${i}`}
              className="result-box"
              style={{ display: 'flex', alignItems: 'baseline', gap: 12, flexWrap: 'wrap' }}
            >
              {e.kind === 'attestation' ? (
                <>
                  <span className={`badge ${e.result ? 'ok' : 'bad'}`}>
                    {e.result ? 'Attested · solvent' : 'Attested · insolvent'}
                  </span>
                  <span className="mono" style={{ fontSize: 13 }}>
                    #{e.onchainId} · root {shortRoot(e.root)} · reserve seq {String(e.reserveSequence)}
                  </span>
                  <span className="muted" style={{ fontSize: 12, marginLeft: 'auto' }}>
                    {formatTimestamp(String(e.ts))}
                  </span>
                </>
              ) : (
                <>
                  <span className="badge warn">Reserve snapshot</span>
                  <span className="mono" style={{ fontSize: 13 }}>
                    {formatXlm(e.totalStroops)} XLM · ledger #{e.sequence.toLocaleString('en-US')}
                  </span>
                  <span className="muted" style={{ fontSize: 12, marginLeft: 'auto' }}>
                    {e.ts ? formatInstant(new Date(e.ts * 1000).toISOString()) : '—'}
                  </span>
                </>
              )}
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
