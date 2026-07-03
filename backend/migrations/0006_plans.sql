-- Subscription plan tiers (monetization).
--
-- Each custodian is on a plan that gates quota-limited features (today: how many
-- webhook endpoints it may register). Defaults to 'free' so existing tenants keep
-- working; an admin moves a tenant to a paid tier. Unknown values are treated as
-- the most restrictive tier by the application, so a bad value can never grant
-- more than 'free'.
ALTER TABLE custodians
    ADD COLUMN IF NOT EXISTS plan TEXT NOT NULL DEFAULT 'free';
