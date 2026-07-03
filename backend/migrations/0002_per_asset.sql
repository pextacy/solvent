-- Multi-asset reserves: record the per-asset breakdown of each reserve snapshot
-- alongside the native total. `total_stroops` continues to count NATIVE (XLM)
-- only — the asset customer liabilities are denominated in, so single-asset
-- coverage stays exact — while `per_asset` discloses every asset the reserve
-- accounts hold for a complete, auditable picture. Defaults to an empty array so
-- existing rows remain valid.
ALTER TABLE reserve_snapshots
    ADD COLUMN IF NOT EXISTS per_asset JSONB NOT NULL DEFAULT '[]'::jsonb; -- [{asset, amount}]
