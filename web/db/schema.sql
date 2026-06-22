-- Solvent — Neon (Postgres) schema.
--
-- Neon holds ONLY generated data (the customer ledger) and derivations of real
-- artifacts (the on-chain attestation mirror, the Merkle nodes). The contract is
-- the source of truth for the attestation and the inclusion result.
--
-- Apply this once, then load generated data with `solvent export` -> web/db/seed.sql.

-- Mirror of on-chain attestations. Every row reflects a real attestation read
-- from the contract; nothing here is fabricated. Used to browse history quickly.
CREATE TABLE IF NOT EXISTS attestations (
  id               BIGSERIAL PRIMARY KEY,
  result           BOOLEAN     NOT NULL,
  timestamp        BIGINT      NOT NULL,          -- guest-committed attestation time
  root             TEXT        NOT NULL,          -- 64-char hex (32-byte root)
  prover           TEXT        NOT NULL,          -- G... account that submitted
  reserve_sequence BIGINT      NOT NULL,          -- ledger sequence reserves were read at
  mirrored_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
  UNIQUE (root, timestamp)
);

-- Generated customer ledger. `leaf_index` is the Merkle-sum tree leaf position
-- (and the leaf's field-element id); `customer_id` is what the UI looks up by.
CREATE TABLE IF NOT EXISTS ledger_entries (
  customer_id TEXT   PRIMARY KEY,
  leaf_index  BIGINT NOT NULL UNIQUE,
  balance     BIGINT NOT NULL CHECK (balance >= 0)
);

-- Every node of the Poseidon2 Merkle-sum tree, by level and index. level 0 is
-- the padded leaf level; the highest level is the single root. A route handler
-- selects sibling nodes from here to assemble a customer's inclusion path.
CREATE TABLE IF NOT EXISTS merkle_nodes (
  level       INT    NOT NULL,
  idx         BIGINT NOT NULL,
  hash        TEXT   NOT NULL,          -- 64-char hex (32-byte node hash)
  subtree_sum BIGINT NOT NULL,
  PRIMARY KEY (level, idx)
);

CREATE INDEX IF NOT EXISTS merkle_nodes_level_idx ON merkle_nodes (level, idx);
