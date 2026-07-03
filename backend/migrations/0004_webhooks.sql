-- Premium monitoring tier: outbound webhook alerting.
--
-- A custodian registers one or more HTTPS endpoints; the webhook dispatcher fires
-- a signed POST whenever the custodian's solvency-alert status *transitions*
-- (e.g. ok -> critical when an attestation goes insolvent or stale). Every alert
-- is derived from real on-chain-mirrored state (the same computation behind the
-- public `/alerts` read), so a webhook is never synthetic. Delivery is at-least-
-- once with bounded retries; the delivery log is queryable for debugging.

-- Registered endpoints. The signing `secret` is generated server-side, returned
-- exactly once at creation (like an API key), and stored so the dispatcher can
-- HMAC-sign each payload. The receiver verifies the `X-Solvent-Signature` header
-- with the same secret, so a delivery cannot be forged or tampered in flight.
CREATE TABLE IF NOT EXISTS webhook_endpoints (
    id           UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
    custodian_id UUID NOT NULL REFERENCES custodians(id) ON DELETE CASCADE,
    url          TEXT NOT NULL,                          -- https target (validated at registration)
    secret       TEXT NOT NULL,                          -- HMAC-SHA256 signing secret (shown once)
    description  TEXT,
    active       BOOLEAN NOT NULL DEFAULT TRUE,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_used_at TIMESTAMPTZ                             -- last successful delivery
);
CREATE INDEX IF NOT EXISTS webhook_endpoints_custodian_idx
    ON webhook_endpoints (custodian_id);

-- Last-observed alert state per custodian, used to detect transitions. The
-- dispatcher seeds this silently on first observation (no firing on registration)
-- and fires only when `fingerprint` changes. `fingerprint` captures the overall
-- status plus the sorted set of active alert codes, so a new or cleared alert is
-- a transition even when the overall status label is unchanged.
CREATE TABLE IF NOT EXISTS webhook_alert_state (
    custodian_id UUID PRIMARY KEY REFERENCES custodians(id) ON DELETE CASCADE,
    status       TEXT NOT NULL,                          -- ok | warning | critical
    fingerprint  TEXT NOT NULL,
    updated_at   TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- One row per (endpoint, transition). Created `pending`, advanced to `delivered`
-- or `failed`. The dispatcher retries `failed`/`pending` rows up to a bounded
-- attempt count on subsequent ticks, giving at-least-once delivery without an
-- external queue.
CREATE TABLE IF NOT EXISTS webhook_deliveries (
    id              UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
    endpoint_id     UUID NOT NULL REFERENCES webhook_endpoints(id) ON DELETE CASCADE,
    custodian_id    UUID NOT NULL REFERENCES custodians(id) ON DELETE CASCADE,
    event_type      TEXT NOT NULL,                       -- e.g. solvency.alert
    payload         JSONB NOT NULL,                      -- exact bytes that were/will be signed
    status          TEXT NOT NULL DEFAULT 'pending',     -- pending | delivered | failed
    attempts        INTEGER NOT NULL DEFAULT 0,
    response_status INTEGER,                             -- HTTP status of the last attempt
    last_error      TEXT,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    delivered_at    TIMESTAMPTZ,
    next_attempt_at TIMESTAMPTZ NOT NULL DEFAULT now()   -- earliest time to (re)try
);
CREATE INDEX IF NOT EXISTS webhook_deliveries_custodian_idx
    ON webhook_deliveries (custodian_id, created_at DESC);
-- Partial index over the work set the dispatcher polls each tick.
CREATE INDEX IF NOT EXISTS webhook_deliveries_pending_idx
    ON webhook_deliveries (next_attempt_at)
    WHERE status <> 'delivered';
