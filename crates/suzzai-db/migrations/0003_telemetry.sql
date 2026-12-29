CREATE TABLE events (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    organization_id uuid NOT NULL,
    environment_id uuid NOT NULL,
    -- Chosen by the SDK, so it is only unique within an environment.
    event_id uuid NOT NULL,
    type text NOT NULL,
    severity text NOT NULL,
    title text NOT NULL,
    occurred_at timestamptz NOT NULL,
    received_at timestamptz NOT NULL DEFAULT now(),
    processed_at timestamptz,
    payload jsonb NOT NULL,
    UNIQUE (environment_id, event_id),
    FOREIGN KEY (organization_id, environment_id)
        REFERENCES environments (organization_id, id) ON DELETE CASCADE
);
CREATE INDEX events_environment ON events (environment_id, id DESC);
CREATE INDEX events_received ON events (received_at);

ALTER TABLE environments ADD COLUMN last_event_at timestamptz;

CREATE TABLE jobs (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    kind text NOT NULL,
    payload jsonb NOT NULL,
    attempts integer NOT NULL DEFAULT 0,
    run_at timestamptz NOT NULL DEFAULT now(),
    -- While in the future, a worker is busy with this job. If the worker dies,
    -- another one takes over once this passes.
    locked_until timestamptz,
    last_error text,
    failed_at timestamptz
);
CREATE INDEX jobs_due ON jobs (run_at, id) WHERE failed_at IS NULL;
