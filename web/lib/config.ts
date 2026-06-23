// Server-side configuration. The web app is a thin frontend over the Solvent
// backend API; it holds no database or contract credentials of its own. The
// backend is the single integration point — it owns Neon, the contract reads,
// and the prover. Read these lazily inside handlers so a missing var surfaces as
// a real error state in the UI rather than crashing the process at import time.

export function backendUrl(): string {
  const url = process.env.SOLVENT_BACKEND_URL ?? 'http://localhost:8080';
  return url.replace(/\/+$/, '');
}

export function custodianSlug(): string {
  const slug = process.env.SOLVENT_CUSTODIAN_SLUG;
  if (!slug) throw new Error('SOLVENT_CUSTODIAN_SLUG is not set');
  return slug;
}

/** Base URL for this custodian's public API on the backend. */
export function custodianBase(): string {
  return `${backendUrl()}/v1/custodians/${encodeURIComponent(custodianSlug())}`;
}
