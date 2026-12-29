-- The model that an organization uses. The key is encrypted.
CREATE TABLE ai_providers (
    organization_id uuid PRIMARY KEY REFERENCES organizations ON DELETE CASCADE,
    provider text NOT NULL CHECK (provider IN ('anthropic', 'openai', 'openai_compatible')),
    model text NOT NULL,
    -- Only for compatible providers. The others have a fixed address.
    base_url text,
    encrypted_key bytea,
    -- The end of the key, to recognize it.
    key_hint text,
    -- Whether new incidents are investigated without anyone asking.
    automatic boolean NOT NULL,
    -- How many investigations may start within 24 hours.
    daily_limit integer NOT NULL CHECK (daily_limit > 0),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CHECK ((provider = 'openai_compatible') = (base_url IS NOT NULL)),
    CHECK (provider = 'openai_compatible' OR encrypted_key IS NOT NULL),
    CHECK ((encrypted_key IS NULL) = (key_hint IS NULL))
);

ALTER TABLE environments ADD COLUMN ai_enabled boolean NOT NULL DEFAULT true;

CREATE TABLE investigations (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    organization_id uuid NOT NULL,
    incident_id uuid NOT NULL,
    trigger text NOT NULL CHECK (trigger IN ('opened', 'reopened', 'critical', 'requested')),
    -- Empty unless it was requested, or when the person's account is gone.
    requested_by uuid REFERENCES users ON DELETE SET NULL,
    status text NOT NULL DEFAULT 'queued'
        CHECK (status IN ('queued', 'running', 'completed', 'failed')),
    -- Set once it runs. The model is replaced by the one that answered.
    provider text,
    model text,
    prompt_version integer,
    result jsonb,
    -- Why it failed, or why it has to be tried again.
    error text,
    -- Includes failed attempts, as far as the provider reported them.
    input_tokens bigint NOT NULL DEFAULT 0,
    output_tokens bigint NOT NULL DEFAULT 0,
    created_at timestamptz NOT NULL DEFAULT now(),
    completed_at timestamptz,
    CHECK ((status = 'completed') = (result IS NOT NULL)),
    CHECK ((status IN ('completed', 'failed')) = (completed_at IS NOT NULL)),
    FOREIGN KEY (organization_id, incident_id)
        REFERENCES incidents (organization_id, id) ON DELETE CASCADE
);
CREATE UNIQUE INDEX investigations_active ON investigations (incident_id)
    WHERE status IN ('queued', 'running');
CREATE INDEX investigations_incident ON investigations (incident_id, id DESC);
CREATE INDEX investigations_newest ON investigations (organization_id, created_at);
