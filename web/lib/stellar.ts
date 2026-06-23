// Read-only access to the Solvent contract on Stellar testnet.
//
// Both calls used here are reads: they are simulated against the RPC, never
// submitted, so they cost nothing and need no signing key. The contract is the
// source of truth for the attestation and the inclusion result.

import { contract } from '@stellar/stellar-sdk';
import { contractId, networkPassphrase, readAccount, rpcUrl } from './config';

/** The exact fields the contract's `Attestation` returns — no invented fields. */
export type Attestation = {
  result: boolean;
  timestamp: bigint;
  root: Buffer;
  prover: string;
  reserve_sequence: number;
};

/** One inclusion-path step, matching the contract's `InclusionStep`. */
export type InclusionStep = {
  sibling_hash: Buffer;
  sibling_sum: bigint;
  current_is_left: boolean;
};

/**
 * The contract's own configuration and counters — every value a real read from
 * the deployed contract (`config()` / `version()` / `count()`). This is what makes
 * the attestation trustworthy: the verifier and the guest image id are PINNED at
 * construction, so only a real proof from this exact program can be stored.
 */
export type ContractInfo = {
  contractId: string;
  admin: string;
  verifier: string;
  imageId: string; // 64-char hex (the pinned guest image id)
  paused: boolean;
  version: number;
  count: number; // attestations written so far
};

let clientPromise: Promise<contract.Client> | null = null;

function getClient(): Promise<contract.Client> {
  if (!clientPromise) {
    const url = rpcUrl();
    clientPromise = contract.Client.from({
      contractId: contractId(),
      networkPassphrase: networkPassphrase(),
      rpcUrl: url,
      allowHttp: url.startsWith('http://'),
      publicKey: readAccount(),
    });
  }
  return clientPromise;
}

/**
 * The latest stored attestation, or `null` when none has been written yet (a
 * real empty state, surfaced as `None` by the contract).
 */
export async function fetchLatestAttestation(): Promise<Attestation | null> {
  const client = (await getClient()) as unknown as {
    latest: () => Promise<{ result: Attestation | null | undefined }>;
  };
  const tx = await client.latest();
  const value = tx.result;
  return value ?? null;
}

/**
 * Read the contract's configuration and counters: the pinned verifier + guest
 * image id, the admin, the pause flag, the interface version, and the number of
 * attestations written. All real on-chain reads (simulated, never submitted).
 */
export async function fetchContractInfo(): Promise<ContractInfo> {
  const client = (await getClient()) as unknown as {
    config: () => Promise<{
      result: { admin: string; verifier: string; image_id: Buffer; paused: boolean };
    }>;
    version: () => Promise<{ result: number }>;
    count: () => Promise<{ result: number }>;
  };
  const [cfg, ver, cnt] = await Promise.all([client.config(), client.version(), client.count()]);
  return {
    contractId: contractId(),
    admin: cfg.result.admin,
    verifier: cfg.result.verifier,
    imageId: cfg.result.image_id.toString('hex'),
    paused: cfg.result.paused,
    version: ver.result,
    count: cnt.result,
  };
}

/**
 * Recompute the customer's Merkle path on-chain against the latest attestation's
 * root. Returns the contract's boolean exactly as returned.
 */
export async function checkInclusion(
  id: bigint,
  balance: bigint,
  path: InclusionStep[],
): Promise<boolean> {
  const client = (await getClient()) as unknown as {
    check_inclusion: (args: {
      id: bigint;
      balance: bigint;
      path: InclusionStep[];
    }) => Promise<{ result: boolean }>;
  };
  const tx = await client.check_inclusion({ id, balance, path });
  return tx.result;
}
