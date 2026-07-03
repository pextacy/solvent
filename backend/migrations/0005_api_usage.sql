-- API usage metering (billing foundation).
--
-- A durable, per-key, per-day request rollup a custodian can be billed from.
-- Authenticated requests are counted in memory by the process (UsageMeter) and a
-- worker flushes the accumulated counts here every interval, incrementing the
-- day's row. The day is computed in UTC so a billing window is timezone-stable.
--
-- `api_key_id` is NOT NULL and cascades with the key: keys are *revoked* (a
-- timestamp), never hard-deleted, so usage is retained for the life of the
-- custodian. Deleting a custodian removes its usage with it.
CREATE TABLE IF NOT EXISTS api_usage (
    custodian_id UUID NOT NULL REFERENCES custodians(id) ON DELETE CASCADE,
    api_key_id   UUID NOT NULL REFERENCES api_keys(id) ON DELETE CASCADE,
    day          DATE NOT NULL,                          -- UTC calendar day
    requests     BIGINT NOT NULL DEFAULT 0 CHECK (requests >= 0),
    updated_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (custodian_id, api_key_id, day)
);
CREATE INDEX IF NOT EXISTS api_usage_custodian_day_idx
    ON api_usage (custodian_id, day DESC);
