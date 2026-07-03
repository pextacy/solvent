'use client';

import { useEffect, useState } from 'react';

// Shared client helpers for the operator/admin console. Every call goes through
// the authenticated passthrough proxy (`/api/backend/...`), which forwards the
// Bearer key to the backend; the backend enforces auth and scope.

export type ApiResult<T> = { ok: boolean; status: number; data: T };

export async function call<T = Record<string, unknown>>(
  path: string,
  opts: { method?: string; body?: unknown; key?: string } = {},
): Promise<ApiResult<T>> {
  const headers: Record<string, string> = { accept: 'application/json' };
  if (opts.key) headers.authorization = `Bearer ${opts.key}`;
  if (opts.body !== undefined) headers['content-type'] = 'application/json';
  const res = await fetch(`/api/backend/${path}`, {
    method: opts.method ?? 'GET',
    headers,
    body: opts.body !== undefined ? JSON.stringify(opts.body) : undefined,
    cache: 'no-store',
  });
  const data = (await res.json().catch(() => ({}))) as T;
  return { ok: res.ok, status: res.status, data };
}

export function errText(data: unknown, status: number): string {
  if (data && typeof data === 'object' && 'error' in data) {
    const e = (data as { error?: unknown }).error;
    if (typeof e === 'string') return e;
  }
  return `request failed (${status})`;
}

export type Res<T> = { loading: boolean; error: string | null; data: T | null };

/** Loads `path` whenever it, the key, or `nonce` changes. `path` null = idle. */
export function useEndpoint<T>(path: string | null, key: string, nonce: number): Res<T> {
  const [res, setRes] = useState<Res<T>>({ loading: false, error: null, data: null });
  useEffect(() => {
    if (!path) return;
    let active = true;
    setRes((r) => ({ ...r, loading: true, error: null }));
    call<T>(path, { key }).then(({ ok, status, data }) => {
      if (!active) return;
      if (!ok) setRes({ loading: false, error: errText(data, status), data: null });
      else setRes({ loading: false, error: null, data });
    });
    return () => {
      active = false;
    };
  }, [path, key, nonce]);
  return res;
}

// ---- Display formatting (shared with the public view's conventions) ----

export function formatXlm(stroops: string | number | null | undefined): string {
  if (stroops === null || stroops === undefined) return '—';
  let n: bigint;
  try {
    n = BigInt(String(stroops));
  } catch {
    return `${stroops}`;
  }
  const whole = n / 10_000_000n;
  const frac = (n % 10_000_000n).toString().padStart(7, '0').replace(/0+$/, '');
  return frac ? `${whole.toLocaleString('en-US')}.${frac}` : whole.toLocaleString('en-US');
}

export function formatInstant(value: string | null | undefined): string {
  if (!value) return '—';
  const d = new Date(value);
  if (Number.isNaN(d.getTime())) return value;
  return d.toISOString().replace('T', ' ').replace('.000Z', '').replace('Z', '') + ' UTC';
}

// Format a Unix timestamp (whole seconds) as the contract stores it. Distinct
// from `formatInstant`, which takes an ISO string from Postgres.
export function formatUnix(seconds: number | null | undefined): string {
  if (seconds === null || seconds === undefined || !Number.isFinite(seconds) || seconds <= 0) {
    return '—';
  }
  return new Date(seconds * 1000)
    .toISOString()
    .replace('T', ' ')
    .replace('.000Z', '')
    .replace('Z', '') + ' UTC';
}

export function short(s: string | null | undefined, head = 8, tail = 6): string {
  if (!s) return '—';
  return s.length > head + tail + 1 ? `${s.slice(0, head)}…${s.slice(-tail)}` : s;
}
