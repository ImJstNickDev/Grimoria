-- Only a cast with the declared trait takes a snapshot. Reporting a roll must
-- neither extend the reaction window nor change who was protected at impact.
ALTER TABLE grimoria.magic_casts ADD COLUMN projectiles_at timestamptz;
CREATE INDEX magic_projectiles_in_session
    ON grimoria.magic_casts (campaign_id,session_id,projectiles_at DESC)
    WHERE projectiles_at IS NOT NULL;

CREATE TABLE grimoria.magic_projectile_protections (
    cast_id uuid NOT NULL REFERENCES grimoria.magic_casts ON DELETE CASCADE,
    target_kind text NOT NULL CHECK (target_kind IN ('character','creature')),
    target_id uuid NOT NULL,
    PRIMARY KEY (cast_id,target_kind,target_id)
);

CREATE FUNCTION grimoria.magic_projectile_open(c grimoria.magic_casts, defender uuid)
RETURNS boolean LANGUAGE sql STABLE AS $$
    SELECT c.projectiles_at >= now() - interval '5 minutes'
        AND c.status IN ('announced','confirmed','resolved')
        AND NOT EXISTS (SELECT FROM grimoria.magic_projectile_protections p
            WHERE (p.cast_id,p.target_kind,p.target_id)=(c.id,'character',defender))
        AND NOT EXISTS (SELECT FROM grimoria.magic_hit_point_results h
            WHERE (h.cast_id,h.target_kind,h.target_id)=(c.id,'character',defender))
        AND EXISTS (
            SELECT FROM grimoria.characters d JOIN grimoria.memberships m
              ON (m.campaign_id,m.account_id)=(d.campaign_id,d.account_id)
            JOIN grimoria.accounts a ON a.id=m.account_id
            WHERE d.id=defender AND d.campaign_id=c.campaign_id AND d.status='active'
              AND m.revoked_at IS NULL AND NOT a.suspended
              AND (jsonb_array_length(COALESCE(c.selection->'targets','[]'))=0
                OR EXISTS (SELECT FROM jsonb_array_elements(c.selection->'targets') t
                  WHERE t->>'kind' IN ('description','area')
                     OR (t->>'kind'='self' AND c.character_id=defender)
                     OR (t->>'kind'='person' AND t->>'id'=grimoria.character_reveal_target(d.reveal_target_id,m.joined_at)::text))))
$$;

CREATE FUNCTION grimoria.magic_reaction_origin_open(r grimoria.spell_reactions)
RETURNS boolean LANGUAGE sql STABLE AS $$
    SELECT r.origin_cast_id IS NULL OR EXISTS (SELECT FROM grimoria.magic_casts c
      WHERE c.id=r.origin_cast_id AND
        CASE WHEN r.trigger='magicMissile' THEN grimoria.magic_projectile_open(c,r.character_id)
             ELSE c.revision=r.origin_revision AND c.status IN ('announced','casting') END)
$$;
