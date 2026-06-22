// Server-side configuration. Values come from the environment (see .env.example).
// Read these lazily inside handlers so a missing var surfaces as a real error
// state in the UI rather than crashing the process at import time.

export function rpcUrl(): string {
  return process.env.STELLAR_RPC_URL ?? 'https://soroban-testnet.stellar.org';
}

export function networkPassphrase(): string {
  return process.env.STELLAR_NETWORK_PASSPHRASE ?? 'Test SDF Network ; September 2015';
}

export function contractId(): string {
  const id = process.env.SOLVENT_CONTRACT_ID;
  if (!id) throw new Error('SOLVENT_CONTRACT_ID is not set');
  return id;
}

export function readAccount(): string {
  const acct = process.env.SOLVENT_READ_ACCOUNT;
  if (!acct) throw new Error('SOLVENT_READ_ACCOUNT is not set');
  return acct;
}

export function databaseUrl(): string {
  const url = process.env.DATABASE_URL;
  if (!url) throw new Error('DATABASE_URL is not set');
  return url;
}
