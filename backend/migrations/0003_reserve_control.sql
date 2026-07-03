-- Reserve-account control proofs. A custodian proves it controls a reserve
-- account (not merely observing a public address) by signing a challenge bound
-- to (custodian, account, sequence) with the account's key; the backend verifies
-- the ed25519 signature against the key the strkey decodes to. We record the
-- proof so the reserve view can show which accounts have a verified control proof
-- and at which sequence — directly addressing the "borrowed/observed address"
-- critique of proof-of-reserves.
ALTER TABLE reserve_accounts
    ADD COLUMN IF NOT EXISTS control_sequence    BIGINT,       -- ledger sequence the proof was bound to
    ADD COLUMN IF NOT EXISTS control_signature   TEXT,         -- hex ed25519 signature over the challenge
    ADD COLUMN IF NOT EXISTS control_verified_at TIMESTAMPTZ;  -- when the proof was accepted
