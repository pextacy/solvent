-- Solvent backend — multi-tenant schema.
--
-- The contract on Stellar is the source of truth for every attestation and
-- inclusion result. This database holds: (1) tenant configuration (custodians,
-- API keys, reserve account sets, schedules), (2) generated customer ledgers and
-- their derived Poseidon2 Merkle-sum nodes, (3) a mirror of on-chain attestations,
-- (4) reserve snapshots, and (5) proof-run bookkeeping. Nothing here is treated as
-- authoritative over the chain.

CREATE EXTENSION IF NOT EXISTS "uuid-ossp";

-- A tenant: one custodian (anchor / issuer / exchange) running Solvent over its
-- own book, against its own deployed contract.
CREATE TABLE IF NOT EXISTS custodians (
    id                     UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
    slug                   TEXT NOT NULL UNIQUE,          -- URL-safe public handle
    name                   TEXT NOT NULL,
    network                TEXT NOT NULL DEFAULT 'testnet',
    contract_id            TEXT NOT NULL,                 -- deployed Soroban C... id
    reserve_source_account TEXT,                          -- G... used to read reserves
    prover_account         TEXT,                          -- G... that submits proofs
    stellar_source         TEXT,                          -- `stellar` CLI identity name (no secret stored)
    paused                 BOOLEAN NOT NULL DEFAULT FALSE,
    created_at             TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at             TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- Hashed API keys. The raw token is shown exactly once at creation; only its
-- SHA-256 hash is stored. `scopes` gates what the key may do.
CREATE TABLE IF NOT EXISTS api_keys (
    id           UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
    custodian_id UUID REFERENCES custodians(id) ON DELETE CASCADE,  -- NULL => global admin key row (unused; admin key is env)
    name         TEXT NOT NULL,
    key_hash     TEXT NOT NULL UNIQUE,                    -- sha256(token) hex
    key_prefix   TEXT NOT NULL,                           -- first chars, for display
    scopes       TEXT[] NOT NULL DEFAULT '{}',            -- {read, operator, admin}
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_used_at TIMESTAMPTZ,
    revoked_at   TIMESTAMPTZ
);
CREATE INDEX IF NOT EXISTS api_keys_custodian_idx ON api_keys (custodian_id);

-- A versioned generated customer ledger. A custodian commits a ledger (which
-- builds its Merkle-sum tree); the committed root must equal the on-chain
-- attestation root produced by proving over the same ledger.
CREATE TABLE IF NOT EXISTS ledgers (
    id            UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
    custodian_id  UUID NOT NULL REFERENCES custodians(id) ON DELETE CASCADE,
    label         TEXT NOT NULL,
    status        TEXT NOT NULL DEFAULT 'draft',          -- draft | committed
    root          TEXT,                                   -- 64-char hex, set on commit
    account_count INTEGER NOT NULL DEFAULT 0,
    liability     BIGINT,                                 -- root sum (operator cross-check)
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    committed_at  TIMESTAMPTZ
);
CREATE INDEX IF NOT EXISTS ledgers_custodian_idx ON ledgers (custodian_id, created_at DESC);

-- Customer rows of a generated ledger. `leaf_index` is the Merkle-sum leaf
-- position (and field-element id); `customer_id` is what a customer looks up by.
CREATE TABLE IF NOT EXISTS ledger_entries (
    ledger_id   UUID NOT NULL REFERENCES ledgers(id) ON DELETE CASCADE,
    customer_id TEXT NOT NULL,
    leaf_index  BIGINT NOT NULL,
    balance     BIGINT NOT NULL CHECK (balance >= 0),
    PRIMARY KEY (ledger_id, customer_id),
    UNIQUE (ledger_id, leaf_index)
);

-- Every node of a committed ledger's Poseidon2 Merkle-sum tree, by level/index.
-- level 0 is the padded leaf level; the highest level is the single root.
CREATE TABLE IF NOT EXISTS merkle_nodes (
    ledger_id   UUID NOT NULL REFERENCES ledgers(id) ON DELETE CASCADE,
    level       INTEGER NOT NULL,
    idx         BIGINT NOT NULL,
    hash        TEXT NOT NULL,                            -- 64-char hex (32-byte node hash)
    subtree_sum BIGINT NOT NULL,
    PRIMARY KEY (ledger_id, level, idx)
);

-- Reserve accounts whose live balances back a custodian's attestation.
CREATE TABLE IF NOT EXISTS reserve_accounts (
    id           UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
    custodian_id UUID NOT NULL REFERENCES custodians(id) ON DELETE CASCADE,
    account      TEXT NOT NULL,                           -- G... account id
    label        TEXT,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (custodian_id, account)
);

-- A point-in-time live read of a custodian's reserve accounts at a fixed ledger
-- sequence. The sequence travels with the data so anyone can reproduce the total.
CREATE TABLE IF NOT EXISTS reserve_snapshots (
    id            UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
    custodian_id  UUID NOT NULL REFERENCES custodians(id) ON DELETE CASCADE,
    sequence      BIGINT NOT NULL,                        -- Stellar ledger sequence
    total_stroops BIGINT NOT NULL,
    per_account   JSONB NOT NULL,                         -- [{account, stroops}]
    taken_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS reserve_snapshots_custodian_idx
    ON reserve_snapshots (custodian_id, taken_at DESC);

-- Mirror of on-chain attestations, written by the indexer from real contract
-- reads. Idempotent per custodian on (root, timestamp).
CREATE TABLE IF NOT EXISTS attestations (
    id               UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
    custodian_id     UUID NOT NULL REFERENCES custodians(id) ON DELETE CASCADE,
    onchain_id       BIGINT NOT NULL,                     -- contract attestation id
    result           BOOLEAN NOT NULL,
    timestamp        BIGINT NOT NULL,                     -- guest-committed time
    root             TEXT NOT NULL,                       -- 64-char hex
    prover           TEXT NOT NULL,
    reserve_sequence BIGINT NOT NULL,
    ledger_id        UUID REFERENCES ledgers(id) ON DELETE SET NULL,  -- matched by root, if known
    mirrored_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- (custodian_id, onchain_id) is the natural key: the contract assigns each
    -- attestation a distinct id. Two attestations can legitimately share a root
    -- AND a timestamp (re-attesting the same ledger at the same committed time),
    -- so do NOT add a unique on (root, timestamp) — it would reject valid mirrors.
    UNIQUE (custodian_id, onchain_id)
);
CREATE INDEX IF NOT EXISTS attestations_custodian_idx
    ON attestations (custodian_id, onchain_id DESC);

-- A proving run: assemble inputs, run the RISC Zero prover (host binary), submit
-- on-chain. Tracks status and the resulting on-chain attestation.
CREATE TABLE IF NOT EXISTS proof_runs (
    id                     UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
    custodian_id           UUID NOT NULL REFERENCES custodians(id) ON DELETE CASCADE,
    ledger_id              UUID NOT NULL REFERENCES ledgers(id) ON DELETE CASCADE,
    status                 TEXT NOT NULL DEFAULT 'queued',  -- queued|running|succeeded|failed
    trigger                TEXT NOT NULL DEFAULT 'manual',  -- manual|scheduled
    reserve_total          BIGINT,
    reserve_sequence       BIGINT,
    root                   TEXT,
    solvent                BOOLEAN,
    onchain_attestation_id BIGINT,
    error                  TEXT,
    logs                   TEXT NOT NULL DEFAULT '',
    created_at             TIMESTAMPTZ NOT NULL DEFAULT now(),
    started_at             TIMESTAMPTZ,
    finished_at            TIMESTAMPTZ
);
CREATE INDEX IF NOT EXISTS proof_runs_custodian_idx
    ON proof_runs (custodian_id, created_at DESC);
CREATE INDEX IF NOT EXISTS proof_runs_status_idx ON proof_runs (status, created_at);

-- A re-attestation schedule: a cron expression that enqueues a proof run over a
-- custodian's current committed ledger.
CREATE TABLE IF NOT EXISTS schedules (
    id            UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
    custodian_id  UUID NOT NULL REFERENCES custodians(id) ON DELETE CASCADE UNIQUE,
    ledger_id     UUID REFERENCES ledgers(id) ON DELETE SET NULL,  -- ledger to prove; defaults to latest committed
    cron          TEXT NOT NULL,                          -- standard 6-field cron (sec min hour dom mon dow)
    enabled       BOOLEAN NOT NULL DEFAULT TRUE,
    last_run_at   TIMESTAMPTZ,
    next_run_at   TIMESTAMPTZ,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);
