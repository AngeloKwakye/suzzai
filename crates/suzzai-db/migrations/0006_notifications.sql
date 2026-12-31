-- Where an organization wants to hear about incidents, and about which ones.
CREATE TABLE destinations (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    organization_id uuid NOT NULL REFERENCES organizations ON DELETE CASCADE,
    name text NOT NULL,
    channel text NOT NULL CHECK (channel IN ('slack', 'email')),
    email text,
    -- Anyone who knows a webhook's address can post to it.
    encrypted_webhook bytea,
    -- Empty for every application, and for environments of any name.
    application_id uuid,
    environment text,
    -- This severity and anything more serious.
    min_severity text NOT NULL
        CHECK (min_severity IN ('critical', 'high', 'medium', 'low', 'informational')),
    on_opened boolean NOT NULL,
    on_investigated boolean NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    CHECK ((channel = 'email') = (email IS NOT NULL)),
    CHECK ((channel = 'slack') = (encrypted_webhook IS NOT NULL)),
    UNIQUE (organization_id, id),
    FOREIGN KEY (organization_id, application_id)
        REFERENCES applications (organization_id, id) ON DELETE CASCADE
);
CREATE UNIQUE INDEX destinations_name ON destinations (organization_id, lower(name));

CREATE TABLE notifications (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    organization_id uuid NOT NULL,
    destination_id uuid NOT NULL,
    -- Empty for a test.
    incident_id uuid,
    kind text NOT NULL CHECK (kind IN ('test', 'opened', 'reopened', 'investigated')),
    status text NOT NULL DEFAULT 'queued' CHECK (status IN ('queued', 'sent', 'failed')),
    attempts integer NOT NULL DEFAULT 0,
    -- Why the last attempt failed.
    error text,
    created_at timestamptz NOT NULL DEFAULT now(),
    finished_at timestamptz,
    CHECK ((kind = 'test') = (incident_id IS NULL)),
    CHECK ((status = 'queued') = (finished_at IS NULL)),
    FOREIGN KEY (organization_id, destination_id)
        REFERENCES destinations (organization_id, id) ON DELETE CASCADE,
    FOREIGN KEY (organization_id, incident_id)
        REFERENCES incidents (organization_id, id) ON DELETE CASCADE
);
CREATE INDEX notifications_newest ON notifications (organization_id, id DESC);
CREATE INDEX notifications_destination ON notifications (destination_id);
CREATE INDEX notifications_incident ON notifications (incident_id);
