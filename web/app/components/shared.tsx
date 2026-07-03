'use client';

import { useEffect, useState } from 'react';

// ---------------------------------------------------------------------------
// Shared types — the shape of the aggregate the `/api/attestation` route returns.
// Every public page reads from this single backend-backed payload so the views
// stay consistent and there is one place that knows the backend contract.
// ---------------------------------------------------------------------------

export type Attestation = {
  onchainId: number;
  result: boolean;
  timestamp: string;
  root: string;
  prover: string;
  reserve_sequence: number;
  mirroredAt: string | null;
};

export type HistoryRow = {
  onchainId: number;
  result: boolean;
  timestamp: string;
  root: string;
  prover: string;
  reserve_sequence: string;
};

export type ContractInfo = {
  contractId: string;
  network: string | null;
  admin: string;
  verifier: string;
  imageId: string;
  paused: boolean;
  version: number;
  count: number;
};

export type ReserveAccount = { account: string; stroops: string };

// One asset the reserve accounts hold. `asset` is "native" or "CODE:ISSUER";
// `amount` is in the asset's smallest unit (stroops for XLM).
export type ReserveAsset = { asset: string; amount: string };

export type Reserves = {
  sequence: number;
  totalStroops: string;
  takenAt: string | null;
  perAccount: ReserveAccount[];
  perAsset: ReserveAsset[];
};

export type ReserveHistoryRow = {
  sequence: number;
  totalStroops: string;
  takenAt: string | null;
};

export type Health = { ready: boolean; database: boolean; network: string | null };

export type Payload = {
  latest: Attestation | null;
  info: ContractInfo | null;
  history: HistoryRow[];
  dbAvailable: boolean;
  reserves: Reserves | null;
  reserveHistory: ReserveHistoryRow[];
  health: Health | null;
};

export type View =
  | { kind: 'loading' }
  | { kind: 'error'; message: string }
  | { kind: 'loaded'; data: Payload };

// ---------------------------------------------------------------------------
// Data hook — every public page calls this. It hits the one aggregate route,
// which fans out to the backend (the single integration point) and reshapes the
// result. The route is shared-cached briefly, so multiple pages reading it in a
// session is cheap.
// ---------------------------------------------------------------------------

export function useSolventData(): View {
  const [view, setView] = useState<View>({ kind: 'loading' });

  useEffect(() => {
    let active = true;
    (async () => {
      try {
        const res = await fetch('/api/attestation', { cache: 'no-store' });
        const json = await res.json();
        if (!active) return;
        if (!res.ok) {
          setView({ kind: 'error', message: json.error ?? `request failed (${res.status})` });
          return;
        }
        setView({ kind: 'loaded', data: json as Payload });
      } catch (e) {
        if (active) setView({ kind: 'error', message: e instanceof Error ? e.message : String(e) });
      }
    })();
    return () => {
      active = false;
    };
  }, []);

  return view;
}

// ---------------------------------------------------------------------------
// Formatters — shared so XLM, timestamps, and roots render identically across
// every page. No invented data; these only reshape what the backend returned.
// ---------------------------------------------------------------------------

export function formatTimestamp(seconds: string): string {
  const n = Number(seconds);
  if (!Number.isFinite(n) || n <= 0) return `${seconds} (raw)`;
  return new Date(n * 1000).toISOString().replace('T', ' ').replace('.000Z', ' UTC');
}

export function shortRoot(hex: string): string {
  return hex.length > 20 ? `${hex.slice(0, 10)}…${hex.slice(-8)}` : hex;
}

// 1 XLM = 10,000,000 stroops. Formats the raw stroop total to XLM without
// floating-point error, trimming trailing zeros in the fractional part.
export function formatXlm(stroops: string): string {
  let n: bigint;
  try {
    n = BigInt(stroops);
  } catch {
    return `${stroops} stroops`;
  }
  const whole = n / 10_000_000n;
  const frac = (n % 10_000_000n).toString().padStart(7, '0').replace(/0+$/, '');
  return frac ? `${whole.toLocaleString('en-US')}.${frac}` : whole.toLocaleString('en-US');
}

export function formatInstant(value: string): string {
  const d = new Date(value);
  if (Number.isNaN(d.getTime())) return value;
  return d.toISOString().replace('T', ' ').replace('.000Z', ' UTC').replace('Z', ' UTC');
}

export function toStroops(v: string): bigint {
  try {
    return BigInt(v);
  } catch {
    return 0n;
  }
}

// ---------------------------------------------------------------------------
// Small shared UI atoms.
// ---------------------------------------------------------------------------

export function CopyButton({ value }: { value: string }) {
  const [copied, setCopied] = useState(false);
  return (
    <button
      type="button"
      className="copy-btn"
      onClick={async () => {
        try {
          await navigator.clipboard.writeText(value);
          setCopied(true);
          setTimeout(() => setCopied(false), 1200);
        } catch {
          /* clipboard unavailable; ignore */
        }
      }}
    >
      {copied ? 'Copied' : 'Copy'}
    </button>
  );
}
