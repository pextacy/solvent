-- Non-negativity guards for the monetary aggregate columns.
--
-- These CHECKs were originally drafted inline in 0001_init.sql, but editing an
-- already-applied migration changes its checksum and makes sqlx::migrate! refuse
-- to boot ("migration was previously applied but has been modified"). So they
-- live here as an additive migration that ALTERs the existing tables instead.
--
-- Every column below is a balance / sum / stroop total that is non-negative by
-- construction (the ledger builder rejects negative balances; reserve reads are
-- unsigned stroops). The constraints make that invariant explicit at the schema
-- level so a future code regression that tried to write a negative surfaces as a
-- DB error instead of a silently wrong attestation input.

ALTER TABLE ledgers
    ADD CONSTRAINT ledgers_liability_nonneg CHECK (liability IS NULL OR liability >= 0);

ALTER TABLE merkle_nodes
    ADD CONSTRAINT merkle_nodes_subtree_sum_nonneg CHECK (subtree_sum >= 0);

ALTER TABLE reserve_snapshots
    ADD CONSTRAINT reserve_snapshots_total_nonneg CHECK (total_stroops >= 0);
