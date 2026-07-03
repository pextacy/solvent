'use client';

import {
  formatInstant,
  formatXlm,
  toStroops,
  useSolventData,
  type ReserveHistoryRow,
  type View,
} from './shared';

// A zero-baseline column sparkline of the reserve total at each snapshot, oldest
// to newest. Bars are scaled to the largest snapshot so heights are honest about
// absolute magnitude; the exact figures live in the table below. No invented
// data — every column is one real snapshot returned by the backend.
function ReserveTrend({ rows }: { rows: ReserveHistoryRow[] }) {
  const chrono = [...rows].reverse();
  const vals = chrono.map((s) => toStroops(s.totalStroops));
  const max = vals.reduce((m, v) => (v > m ? v : m), 0n);
  const min = vals.reduce((m, v) => (v < m ? v : m), vals[0] ?? 0n);

  return (
    <>
      <div className="card-head" style={{ marginTop: 28 }}>
        <h2>Reserve trend</h2>
        <span className="label">{chrono.length} snapshots · oldest → newest</span>
      </div>
      <p className="muted" style={{ fontSize: 13, margin: '0 0 4px' }}>
        Total reserves at each snapshot. Bars scale to the largest snapshot, so near-level columns
        mean steady backing — the exact figures are in the table below.
      </p>
      <div
        className="spark"
        role="img"
        aria-label={`Reserve total across ${chrono.length} snapshots, from ${formatXlm(
          vals[0]?.toString() ?? '0',
        )} to ${formatXlm(vals[vals.length - 1]?.toString() ?? '0')} XLM`}
      >
        {chrono.map((s, i) => {
          const v = vals[i];
          const pct = max > 0n ? Math.max(6, Number((v * 1000n) / max) / 10) : 6;
          const latest = i === chrono.length - 1;
          return (
            <div className="spark-col" key={`${s.sequence}:${i}`}>
              <div
                className={`spark-bar${latest ? ' latest' : ''}`}
                style={{ height: `${pct}%` }}
                title={`#${s.sequence.toLocaleString('en-US')} · ${formatXlm(s.totalStroops)} XLM${
                  s.takenAt ? ` · ${formatInstant(s.takenAt)}` : ''
                }`}
              />
            </div>
          );
        })}
      </div>
      <div className="spark-axis">
        <span>{chrono[0]?.takenAt ? formatInstant(chrono[0].takenAt) : `#${chrono[0]?.sequence}`}</span>
        <span className="muted">
          {formatXlm(min.toString())} – {formatXlm(max.toString())} XLM
        </span>
        <span>
          {chrono[chrono.length - 1]?.takenAt
            ? formatInstant(chrono[chrono.length - 1].takenAt as string)
            : `#${chrono[chrono.length - 1]?.sequence}`}
        </span>
      </div>
    </>
  );
}

export default function ReservesPanel() {
  const view: View = useSolventData();

  if (view.kind === 'loading') {
    return (
      <section className="card">
        <h2>Live reserves</h2>
        <div className="state">Reading reserves from Stellar testnet…</div>
      </section>
    );
  }

  if (view.kind === 'error') {
    return (
      <section className="card">
        <h2>Live reserves</h2>
        <div className="error">Could not read reserves: {view.message}</div>
      </section>
    );
  }

  const { reserves, reserveHistory } = view.data;

  if (!reserves) {
    return (
      <section className="card">
        <h2>Live reserves</h2>
        <div className="state">
          No reserve snapshot has been taken yet. Once the indexer reads the reserve accounts, the
          live backing appears here.
        </div>
      </section>
    );
  }

  return (
    <section className="card" id="reserves">
      <div className="card-head">
        <h2>Live reserves</h2>
        <span className="label">Bound at a fixed sequence</span>
      </div>
      <p className="muted lede">
        The reserve side of the proof, read live from real Stellar testnet accounts at a fixed
        ledger sequence — never an asserted number. The proof shows that these reserves cover the
        total liability; the liability itself stays private.
      </p>
      <div className="stat-grid">
        <div className="stat">
          <div className="stat-value">{formatXlm(reserves.totalStroops)}</div>
          <div className="stat-label">Total reserves (XLM)</div>
        </div>
        <div className="stat">
          <div className="stat-value">#{reserves.sequence.toLocaleString('en-US')}</div>
          <div className="stat-label">Ledger sequence</div>
        </div>
        <div className="stat">
          <div className="stat-value">{reserves.perAccount.length}</div>
          <div className="stat-label">Reserve accounts</div>
        </div>
        {reserves.takenAt && (
          <div className="stat">
            <div className="stat-value" style={{ fontSize: 16 }}>
              {formatInstant(reserves.takenAt)}
            </div>
            <div className="stat-label">Snapshot taken</div>
          </div>
        )}
      </div>

      {reserves.perAccount.length > 0 && (
        <>
          <div className="card-head" style={{ marginTop: 28 }}>
            <h2>Per-account breakdown</h2>
            <span className="label">{reserves.perAccount.length} reserve accounts</span>
          </div>
          <p className="muted" style={{ fontSize: 13, margin: '0 0 4px' }}>
            The exact testnet accounts whose live balances sum to the reserve total above. Anyone
            can re-read these at the bound ledger sequence to reproduce the figure.
          </p>
          <table className="history">
            <thead>
              <tr>
                <th>Reserve account</th>
                <th style={{ textAlign: 'right' }}>Balance (XLM)</th>
              </tr>
            </thead>
            <tbody>
              {reserves.perAccount.map((a) => (
                <tr key={a.account}>
                  <td className="mono">{a.account}</td>
                  <td style={{ textAlign: 'right' }}>{formatXlm(a.stroops)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </>
      )}

      {reserves.perAsset.some((a) => a.asset !== 'native') && (
        <>
          <div className="card-head" style={{ marginTop: 28 }}>
            <h2>Reserve assets held</h2>
            <span className="label">{reserves.perAsset.length} assets</span>
          </div>
          <p className="muted" style={{ fontSize: 13, margin: '0 0 4px' }}>
            Every asset the reserve accounts hold, read live at the bound sequence. Native XLM is the
            asset liabilities are denominated in, so it is what counts toward coverage; other assets
            are disclosed in full for a complete reserve picture.
          </p>
          <table className="history">
            <thead>
              <tr>
                <th>Asset</th>
                <th style={{ textAlign: 'right' }}>Amount</th>
                <th>Counts toward coverage</th>
              </tr>
            </thead>
            <tbody>
              {reserves.perAsset.map((a) => {
                const isNative = a.asset === 'native';
                const [code, issuer] = isNative ? ['XLM', ''] : a.asset.split(':');
                return (
                  <tr key={a.asset}>
                    <td className="mono" title={issuer ? `Issuer: ${issuer}` : 'Native asset'}>
                      {code}
                    </td>
                    <td style={{ textAlign: 'right' }}>{formatXlm(a.amount)}</td>
                    <td className="muted">{isNative ? 'Yes (liability asset)' : 'Disclosed'}</td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </>
      )}

      {reserveHistory.length > 1 && (
        <>
          <ReserveTrend rows={reserveHistory} />

          <div className="card-head" style={{ marginTop: 28 }}>
            <h2>Reserve history</h2>
            <span className="label">{reserveHistory.length} snapshots · newest first</span>
          </div>
          <p className="muted" style={{ fontSize: 13, margin: '0 0 4px' }}>
            Reserve snapshots taken over time, each bound to the Stellar ledger sequence it was read
            at.
          </p>
          <table className="history">
            <thead>
              <tr>
                <th>Ledger seq.</th>
                <th style={{ textAlign: 'right' }}>Total (XLM)</th>
                <th>Taken</th>
              </tr>
            </thead>
            <tbody>
              {reserveHistory.map((s, i) => (
                <tr key={`${s.sequence}:${i}`}>
                  <td>#{s.sequence.toLocaleString('en-US')}</td>
                  <td style={{ textAlign: 'right' }}>{formatXlm(s.totalStroops)}</td>
                  <td className="muted">{s.takenAt ? formatInstant(s.takenAt) : '—'}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </>
      )}
    </section>
  );
}
