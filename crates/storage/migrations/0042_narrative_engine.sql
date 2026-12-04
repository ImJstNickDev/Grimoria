CREATE TABLE grimoria.narrative_runs (
    id uuid PRIMARY KEY,
    campaign_id uuid NOT NULL REFERENCES grimoria.campaigns ON DELETE CASCADE,
    author_id uuid NOT NULL REFERENCES grimoria.accounts,
    author_epoch uuid NOT NULL,
    authority_id uuid NOT NULL REFERENCES grimoria.accounts,
    authority_epoch uuid NOT NULL,
    revision_id uuid REFERENCES grimoria.narrative_revisions,
    simulation_graph jsonb,
    title text NOT NULL,
    revision bigint NOT NULL DEFAULT 0,
    state jsonb NOT NULL,
    notice jsonb NOT NULL,
    finished boolean NOT NULL DEFAULT false,
    next_wake_ms bigint,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    updated_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    CHECK ((revision_id IS NULL) = (simulation_graph IS NOT NULL)),
    UNIQUE (campaign_id,id)
);
CREATE INDEX narrative_runs_recent ON grimoria.narrative_runs(campaign_id,finished,created_at DESC);
CREATE INDEX narrative_runs_due ON grimoria.narrative_runs(next_wake_ms) WHERE NOT finished AND next_wake_ms IS NOT NULL;
CREATE TABLE grimoria.narrative_run_members (
    run_id uuid NOT NULL,
    campaign_id uuid NOT NULL,
    character_id uuid NOT NULL,
    account_id uuid NOT NULL,
    joined_at timestamptz NOT NULL,
    revoked boolean NOT NULL DEFAULT false,
    expected_publication uuid,
    prompt text,
    revision bigint NOT NULL DEFAULT 0,
    projection jsonb,
    PRIMARY KEY (run_id,character_id),
    UNIQUE (run_id,account_id),
    FOREIGN KEY (campaign_id,run_id) REFERENCES grimoria.narrative_runs(campaign_id,id) ON DELETE CASCADE,
    FOREIGN KEY (campaign_id,character_id) REFERENCES grimoria.characters(campaign_id,id),
    FOREIGN KEY (campaign_id,account_id) REFERENCES grimoria.memberships(campaign_id,account_id)
);
CREATE INDEX narrative_run_player ON grimoria.narrative_run_members(campaign_id,account_id) WHERE NOT revoked;
CREATE VIEW grimoria.narrative_run_audience AS
SELECT p.* FROM grimoria.narrative_run_members p
JOIN grimoria.memberships m ON (m.campaign_id,m.account_id,m.joined_at)=(p.campaign_id,p.account_id,p.joined_at)
JOIN grimoria.accounts a ON a.id=m.account_id AND NOT a.suspended
JOIN grimoria.characters c ON (c.campaign_id,c.id,c.account_id)=(p.campaign_id,p.character_id,p.account_id)
WHERE NOT p.revoked AND m.role='player' AND m.revoked_at IS NULL AND c.status='active';
-- Each durable domain result belongs to one activation and its authorized recipient.
CREATE TABLE grimoria.narrative_run_effects (
    run_id uuid NOT NULL REFERENCES grimoria.narrative_runs(id) ON DELETE CASCADE,
    effect_id text NOT NULL,
    activation_id text NOT NULL,
    character_id uuid NOT NULL,
    kind text NOT NULL,
    output_id uuid,
    applied_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    domain_revision int NOT NULL DEFAULT 0,
    waiting boolean NOT NULL DEFAULT false,
    PRIMARY KEY (run_id,effect_id,character_id)
);
CREATE INDEX narrative_engine_waiting ON grimoria.narrative_run_effects(kind,output_id) WHERE waiting;
ALTER TABLE grimoria.narrative_revisions ADD COLUMN engine_output boolean NOT NULL DEFAULT false;
ALTER TABLE grimoria.narrative_playbacks ADD COLUMN completion text CHECK (completion IN ('finished','interrupted'));
ALTER TABLE grimoria.notifications DROP CONSTRAINT notifications_target_kind_check;
ALTER TABLE grimoria.notifications ADD CHECK (target_kind IN ('roll','publication','chat','experience'));

CREATE TABLE grimoria.narrative_simulation_effects (
    run_id uuid NOT NULL REFERENCES grimoria.narrative_runs(id) ON DELETE CASCADE,
    position bigint GENERATED ALWAYS AS IDENTITY,
    effect_id text NOT NULL,
    detail jsonb NOT NULL,
    PRIMARY KEY (run_id,effect_id)
);
ALTER TABLE grimoria.narrative_publications ADD COLUMN archived_by_default boolean NOT NULL DEFAULT true;
CREATE FUNCTION grimoria.expire_transient_program() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF OLD.is_current AND NOT NEW.is_current AND NEW.revealed_at IS NULL AND EXISTS (
        SELECT FROM grimoria.narrative_publications WHERE id=NEW.publication_id AND NOT archived_by_default
    ) THEN NEW.hidden_at := coalesce(NEW.hidden_at,clock_timestamp()); END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER expire_transient_program BEFORE UPDATE OF is_current ON grimoria.narrative_targets
    FOR EACH ROW EXECUTE FUNCTION grimoria.expire_transient_program();

-- Signals contain no private inputs. The worker re-reads domain state under lock.
CREATE TABLE grimoria.narrative_run_signals (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    run_id uuid NOT NULL REFERENCES grimoria.narrative_runs ON DELETE CASCADE
);
CREATE INDEX narrative_run_signals_run ON grimoria.narrative_run_signals(run_id,id);
CREATE FUNCTION grimoria.signal_engine_effect() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE target uuid;
BEGIN
    IF TG_TABLE_NAME='narrative_roll_targets' THEN target := NEW.roll_id;
    ELSE target := NEW.publication_id; END IF;
    INSERT INTO grimoria.narrative_run_signals(run_id)
        SELECT DISTINCT e.run_id FROM grimoria.narrative_run_effects e WHERE e.output_id=target AND (e.waiting OR (TG_TABLE_NAME='narrative_roll_targets' AND e.kind='roll'));
    RETURN NEW;
END $$;
CREATE TRIGGER engine_roll_changed AFTER UPDATE OF status,total ON grimoria.narrative_roll_targets
    FOR EACH ROW EXECUTE FUNCTION grimoria.signal_engine_effect();
CREATE TRIGGER engine_media_ended AFTER UPDATE OF completion ON grimoria.narrative_playbacks
    FOR EACH ROW EXECUTE FUNCTION grimoria.signal_engine_effect();
CREATE TRIGGER engine_program_changed AFTER UPDATE OF is_current,playback_id ON grimoria.narrative_targets
    FOR EACH ROW EXECUTE FUNCTION grimoria.signal_engine_effect();
CREATE FUNCTION grimoria.signal_engine_membership() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_TABLE_NAME='characters' THEN
        INSERT INTO grimoria.narrative_run_signals(run_id) SELECT run_id FROM grimoria.narrative_run_members
            WHERE campaign_id=NEW.campaign_id AND character_id=NEW.id AND NOT revoked;
    ELSIF TG_TABLE_NAME='memberships' THEN
        INSERT INTO grimoria.narrative_run_signals(run_id) SELECT id FROM grimoria.narrative_runs
            WHERE campaign_id=NEW.campaign_id AND authority_id=NEW.account_id AND NOT finished;
        INSERT INTO grimoria.narrative_run_signals(run_id) SELECT run_id FROM grimoria.narrative_run_members
            WHERE campaign_id=NEW.campaign_id AND account_id=NEW.account_id AND NOT revoked;
    ELSE
        INSERT INTO grimoria.narrative_run_signals(run_id) SELECT id FROM grimoria.narrative_runs
            WHERE authority_id=NEW.id AND NOT finished;
        INSERT INTO grimoria.narrative_run_signals(run_id) SELECT run_id FROM grimoria.narrative_run_members
            WHERE account_id=NEW.id AND NOT revoked;
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER engine_character_changed AFTER UPDATE OF status,account_id ON grimoria.characters
    FOR EACH ROW WHEN (OLD.status IS DISTINCT FROM NEW.status OR OLD.account_id IS DISTINCT FROM NEW.account_id)
    EXECUTE FUNCTION grimoria.signal_engine_membership();
CREATE TRIGGER engine_membership_changed AFTER UPDATE OF revoked_at,role,joined_at ON grimoria.memberships
    FOR EACH ROW EXECUTE FUNCTION grimoria.signal_engine_membership();
CREATE TRIGGER engine_account_suspended AFTER UPDATE OF suspended ON grimoria.accounts
    FOR EACH ROW WHEN (OLD.suspended IS DISTINCT FROM NEW.suspended) EXECUTE FUNCTION grimoria.signal_engine_membership();

CREATE TABLE grimoria.narrative_simulation_commands (
    campaign_id uuid NOT NULL REFERENCES grimoria.campaigns ON DELETE CASCADE,
    author_id uuid NOT NULL,
    enrollment uuid NOT NULL,
    command_id uuid NOT NULL,
    fingerprint bytea NOT NULL,
    outcome jsonb,
    PRIMARY KEY (campaign_id,author_id,enrollment,command_id)
);
CREATE INDEX narrative_run_effect_lookup ON grimoria.narrative_run_effects(output_id,character_id) WHERE output_id IS NOT NULL;
