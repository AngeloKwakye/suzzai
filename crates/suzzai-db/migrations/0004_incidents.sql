-- Events with the same cause. The count includes events that were deleted
-- since because of their age.
CREATE TABLE issues (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    organization_id uuid NOT NULL,
    environment_id uuid NOT NULL,
    fingerprint bytea NOT NULL,
    title text NOT NULL,
    occurrences bigint NOT NULL DEFAULT 1,
    first_seen_at timestamptz NOT NULL,
    last_seen_at timestamptz NOT NULL,
    UNIQUE (environment_id, fingerprint),
    UNIQUE (organization_id, id),
    FOREIGN KEY (organization_id, environment_id)
        REFERENCES environments (organization_id, id) ON DELETE CASCADE
);

ALTER TABLE events
    ADD COLUMN issue_id uuid,
    ADD FOREIGN KEY (organization_id, issue_id)
        REFERENCES issues (organization_id, id) ON DELETE SET NULL (issue_id);
CREATE INDEX events_issue ON events (issue_id, id DESC);

CREATE TABLE incidents (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    organization_id uuid NOT NULL,
    issue_id uuid NOT NULL,
    severity text NOT NULL
        CHECK (severity IN ('critical', 'high', 'medium', 'low', 'informational')),
    status text NOT NULL DEFAULT 'open'
        CHECK (status IN ('open', 'investigating', 'acknowledged', 'resolved', 'ignored')),
    assignee_id uuid,
    detected_at timestamptz NOT NULL DEFAULT now(),
    -- When it was detected or last reopened.
    opened_at timestamptz NOT NULL DEFAULT now(),
    resolved_at timestamptz,
    CHECK ((status = 'resolved') = (resolved_at IS NOT NULL)),
    UNIQUE (organization_id, id),
    FOREIGN KEY (organization_id, issue_id)
        REFERENCES issues (organization_id, id) ON DELETE CASCADE,
    -- Someone who leaves the organization is no longer assigned.
    FOREIGN KEY (organization_id, assignee_id)
        REFERENCES organization_members (organization_id, user_id) ON DELETE SET NULL (assignee_id)
);
CREATE UNIQUE INDEX incidents_unresolved ON incidents (issue_id) WHERE status <> 'resolved';
CREATE INDEX incidents_issue ON incidents (issue_id, id DESC);
CREATE INDEX incidents_newest ON incidents (organization_id, opened_at DESC, id DESC);
CREATE INDEX incidents_assignee ON incidents (organization_id, assignee_id);

-- An incident's timeline. Rows are only ever added.
CREATE TABLE incident_activity (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    organization_id uuid NOT NULL,
    incident_id uuid NOT NULL,
    -- Empty when suzzai did it, or when the person's account is gone.
    actor_id uuid REFERENCES users ON DELETE SET NULL,
    kind text NOT NULL,
    data jsonb NOT NULL DEFAULT '{}',
    created_at timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (organization_id, incident_id)
        REFERENCES incidents (organization_id, id) ON DELETE CASCADE
);
CREATE INDEX incident_activity_incident ON incident_activity (incident_id, id);
