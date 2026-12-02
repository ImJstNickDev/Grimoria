ALTER TABLE grimoria.character_disclosures
    DROP CONSTRAINT character_disclosures_field_check,
    ADD CONSTRAINT character_disclosures_field_check CHECK (field IN ('name','illustration','class','level')),
    ADD COLUMN id uuid NOT NULL DEFAULT gen_random_uuid(),
    ADD COLUMN owner_joined_at timestamptz,
    ADD COLUMN revoked_at timestamptz,
    ALTER COLUMN created_at SET DEFAULT clock_timestamp();

-- The original uniqueness rule prevented a later owner grant when a Dungeon
-- Master had already granted the same field. Preserve both originals and new
-- grants as separate records, including after revocation.
DO $$
DECLARE original_constraint text;
BEGIN
    SELECT conname INTO STRICT original_constraint FROM pg_constraint
    WHERE conrelid = 'grimoria.character_disclosures'::regclass AND contype = 'u';
    EXECUTE format('ALTER TABLE grimoria.character_disclosures DROP CONSTRAINT %I', original_constraint);
END
$$;

ALTER TABLE grimoria.character_disclosures
    ADD PRIMARY KEY (id),
    ADD UNIQUE (campaign_id, id);
CREATE UNIQUE INDEX character_disclosures_event_key
    ON grimoria.character_disclosures (campaign_id, subject_character_id, field, audience_character_id, created_at)
    NULLS NOT DISTINCT;
CREATE INDEX character_disclosures_current_subject
    ON grimoria.character_disclosures (campaign_id, subject_character_id, field)
    WHERE owner_joined_at IS NOT NULL AND revoked_at IS NULL;

CREATE TABLE grimoria.character_disclosure_recipients (
    campaign_id uuid NOT NULL,
    disclosure_id uuid NOT NULL,
    account_id uuid NOT NULL,
    character_id uuid NOT NULL,
    joined_at timestamptz NOT NULL,
    PRIMARY KEY (disclosure_id, account_id),
    FOREIGN KEY (campaign_id, disclosure_id) REFERENCES grimoria.character_disclosures(campaign_id, id),
    FOREIGN KEY (campaign_id, character_id) REFERENCES grimoria.characters(campaign_id, id),
    FOREIGN KEY (campaign_id, account_id) REFERENCES grimoria.memberships(campaign_id, account_id)
);
CREATE INDEX character_disclosure_recipients_member
    ON grimoria.character_disclosure_recipients (campaign_id, account_id, joined_at);

-- A former Dungeon Master disclosure never becomes consent from this player.
-- The old row and the original audit entry keep their author and date.
UPDATE grimoria.character_disclosures d
SET owner_joined_at = m.joined_at
FROM grimoria.characters c
JOIN grimoria.memberships m ON m.campaign_id = c.campaign_id AND m.account_id = c.account_id
WHERE c.campaign_id = d.campaign_id AND c.id = d.subject_character_id
    AND d.created_by = c.account_id AND m.role = 'player' AND m.revoked_at IS NULL
    AND m.joined_at <= d.created_at;

-- A targeted legacy grant proves its exact recipient was active. For a
-- campaign-wide grant the old service did not record recipients. A prior
-- audit from a separate operation that required an already-active character
-- proves activation had committed before that audit. Activation itself
-- does not give that guarantee. The owner can share with today's active party.
INSERT INTO grimoria.character_disclosure_recipients
    (campaign_id, disclosure_id, account_id, character_id, joined_at)
SELECT d.campaign_id, d.id, c.account_id, c.id, m.joined_at
FROM grimoria.character_disclosures d
JOIN grimoria.characters c ON c.campaign_id = d.campaign_id AND c.status = 'active'
JOIN grimoria.memberships m ON m.campaign_id = c.campaign_id AND m.account_id = c.account_id
WHERE d.owner_joined_at IS NOT NULL AND c.account_id <> d.created_by
    AND m.role = 'player' AND m.revoked_at IS NULL AND m.joined_at <= d.created_at
    AND c.created_at <= d.created_at
    AND (d.audience_character_id = c.id OR (
        d.audience_character_id IS NULL AND EXISTS (
            SELECT FROM grimoria.audit_entries proof
            WHERE proof.campaign_id = c.campaign_id AND proof.subject_id = c.id
                AND proof.action IN ('character.name.reveal',
                    'character.advancement.unlock', 'character.advancement.complete')
                AND proof.occurred_at < d.created_at
        )
    ));

CREATE OR REPLACE VIEW grimoria.visible_character_disclosure_grants AS
SELECT d.campaign_id, recipient.account_id, d.subject_character_id, d.field,
       d.audience_character_id, d.created_at
FROM grimoria.character_disclosures d
JOIN grimoria.character_disclosure_recipients recipient
    ON (recipient.campaign_id, recipient.disclosure_id) = (d.campaign_id, d.id)
JOIN grimoria.characters subject ON (subject.campaign_id, subject.id) = (d.campaign_id, d.subject_character_id)
    AND subject.account_id = d.created_by AND subject.status = 'active'
JOIN grimoria.memberships owner ON (owner.campaign_id, owner.account_id) = (subject.campaign_id, subject.account_id)
    AND owner.role = 'player' AND owner.revoked_at IS NULL AND owner.joined_at = d.owner_joined_at
JOIN grimoria.accounts author ON author.id = owner.account_id AND NOT author.suspended
JOIN grimoria.memberships member ON (member.campaign_id, member.account_id) = (recipient.campaign_id, recipient.account_id)
    AND member.role = 'player' AND member.revoked_at IS NULL AND member.joined_at = recipient.joined_at
JOIN grimoria.accounts account ON account.id = member.account_id AND NOT account.suspended
JOIN grimoria.characters viewer ON (viewer.campaign_id, viewer.id) = (recipient.campaign_id, recipient.character_id)
    AND viewer.account_id = member.account_id AND viewer.status = 'active'
WHERE d.revoked_at IS NULL
    AND (d.audience_character_id IS NULL OR d.audience_character_id = viewer.id);

-- The opaque target a player chooses represents a specific membership epoch.
-- Rejoining must invalidate both earlier grants and delayed target selections.
CREATE FUNCTION grimoria.character_reveal_target(character_key uuid, membership_joined_at timestamptz)
RETURNS uuid LANGUAGE sql IMMUTABLE STRICT AS $$
    SELECT left(encode(sha256(uuid_send($1) || timestamptz_send($2)), 'hex'), 32)::uuid
$$;

CREATE FUNCTION grimoria.character_identity_level(state jsonb)
RETURNS integer LANGUAGE sql IMMUTABLE STRICT AS $$
    SELECT CASE WHEN jsonb_typeof($1->'level') = 'number' AND ($1->>'level') ~ '^([1-9]|1[0-9]|20)$'
                THEN ($1->>'level')::integer END
$$;

-- An identity grant supplies a class name only when the exact, pinned entry
-- can be read separately by this viewer. Never emit reference IDs or counts.
CREATE FUNCTION grimoria.character_identity_classes(campaign uuid, character_id uuid, viewer uuid, is_dm boolean, build jsonb)
RETURNS text[] LANGUAGE sql STABLE STRICT AS $$
    SELECT array_agg(names.label ORDER BY names.first_level)
    FROM (
        SELECT t.summary->>'name' AS label, min(choice.level) AS first_level
        FROM grimoria.catalog_references p
        JOIN grimoria.catalog_entry_details e
            ON (e.release_id,e.entry_id,e.revision) = (p.release_id,p.entry_id,p.revision)
        JOIN grimoria.catalog_releases r ON r.id = e.release_id
        JOIN LATERAL jsonb_array_elements(
            CASE WHEN jsonb_typeof($5->'classes') = 'array' THEN $5->'classes' ELSE '[]' END
        ) WITH ORDINALITY AS choice(ref, level)
            ON (e.pack_id,e.version,e.entry_id,e.revision::text) =
               (choice.ref->>'packId',choice.ref->>'packVersion',choice.ref->>'entryId',choice.ref->>'revision')
        CROSS JOIN LATERAL grimoria.catalog_localized_entry(e.release_id,e.entry_id,
            COALESCE((SELECT language FROM grimoria.catalog_language_preferences WHERE account_id=$3),'it')) t
        WHERE p.campaign_id = $1 AND p.character_id = $2 AND e.kind = 'class'
            AND (r.campaign_id IS NULL OR r.campaign_id = $1)
            AND grimoria.catalog_entry_visible($1,$3,$4,e.release_id,e.entry_id,e.visibility)
            AND NOT EXISTS (
                SELECT FROM grimoria.campaign_catalog_entries current
                WHERE current.campaign_id = $1 AND current.entry_id = e.entry_id
                    AND NOT grimoria.catalog_entry_visible($1,$3,$4,current.release_id,current.entry_id,current.visibility)
            )
        GROUP BY t.summary->>'name'
    ) names
$$;

-- This file belongs to the identity projection. Generic campaign asset lists
-- and sharing routes never see it. A replacement receives a new public token.
CREATE TABLE grimoria.character_illustrations (
    token uuid PRIMARY KEY,
    campaign_id uuid NOT NULL,
    character_id uuid NOT NULL,
    uploaded_by uuid NOT NULL,
    media_type text NOT NULL CHECK (media_type IN ('image/png','image/jpeg','image/webp')),
    content bytea NOT NULL CHECK (octet_length(content) BETWEEN 1 AND 5242880),
    UNIQUE (campaign_id, character_id),
    FOREIGN KEY (campaign_id, character_id) REFERENCES grimoria.characters(campaign_id, id) ON DELETE CASCADE,
    FOREIGN KEY (campaign_id, uploaded_by) REFERENCES grimoria.memberships(campaign_id, account_id)
);
