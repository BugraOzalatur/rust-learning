-- One table holds every job and its whole lifecycle. Status transitions:
--   queued → running (claim) → succeeded | queued (retry, later run_at) | dead | cancelled
--   running → queued | dead (lease expired: reaper)          queued → cancelled (cancel)
--   dead | cancelled → queued (manual retry)
CREATE TABLE jobs (
    id               uuid PRIMARY KEY,
    queue            text        NOT NULL CHECK (queue ~ '^[a-z0-9_-]{1,64}$'),
    kind             text        NOT NULL CHECK (kind ~ '^[a-z0-9_.-]{1,64}$'),
    payload          jsonb       NOT NULL,
    status           text        NOT NULL DEFAULT 'queued'
                     CHECK (status IN ('queued', 'running', 'succeeded', 'cancelled', 'dead')),
    priority         smallint    NOT NULL DEFAULT 0 CHECK (priority BETWEEN -100 AND 100),
    attempts         integer     NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    max_attempts     integer     NOT NULL CHECK (max_attempts BETWEEN 1 AND 100),
    run_at           timestamptz NOT NULL DEFAULT now(),
    idempotency_key  text        CHECK (length(idempotency_key) BETWEEN 1 AND 200),
    locked_by        text,
    lease_until      timestamptz,
    -- Fencing token: new on every claim. Heartbeats and result writes must present it, so a
    -- stale attempt (even one from the same worker) can never touch a later claim.
    lease_id         uuid,
    cancel_requested boolean     NOT NULL DEFAULT false,
    last_error       text,
    result           jsonb,
    created_at       timestamptz NOT NULL DEFAULT now(),
    updated_at       timestamptz NOT NULL DEFAULT now(),
    finished_at      timestamptz,
    -- A running job always has an owner and a lease; nothing else does.
    CHECK ((status = 'running') = (locked_by IS NOT NULL AND lease_until IS NOT NULL AND lease_id IS NOT NULL))
);

-- Idempotent submission: one job per (queue, key).
CREATE UNIQUE INDEX jobs_idempotency ON jobs (queue, idempotency_key) WHERE idempotency_key IS NOT NULL;
-- Claim: ready jobs of a queue in priority order. Partial, so finished jobs don't bloat it.
CREATE INDEX jobs_ready ON jobs (queue, priority DESC, run_at, id) WHERE status = 'queued';
-- Reaper (expired leases) and heartbeat/release (by worker).
CREATE INDEX jobs_leases ON jobs (lease_until) WHERE status = 'running';
CREATE INDEX jobs_locked_by ON jobs (locked_by) WHERE status = 'running';
-- Listing (newest first, keyset cursor) and retention.
CREATE INDEX jobs_created ON jobs (created_at DESC, id DESC);
CREATE INDEX jobs_finished ON jobs (finished_at) WHERE status IN ('succeeded', 'cancelled');

-- Wake idle workers when a job becomes ready now. Notifications are hints: workers also poll,
-- so a lost notification (listener reconnecting) only adds latency.
CREATE FUNCTION jobs_notify() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    PERFORM pg_notify('jobs', NEW.queue);
    RETURN NULL;
END
$$;
CREATE TRIGGER jobs_notify AFTER INSERT OR UPDATE OF status ON jobs
    FOR EACH ROW WHEN (NEW.status = 'queued' AND NEW.run_at <= now())
    EXECUTE FUNCTION jobs_notify();
