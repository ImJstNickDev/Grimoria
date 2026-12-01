CREATE TABLE grimoria.homebrew_drafts (
    id uuid PRIMARY KEY,
    campaign_id uuid NOT NULL REFERENCES grimoria.campaigns(id) ON DELETE CASCADE,
    version integer NOT NULL DEFAULT 1 CHECK (version > 0),
    entry jsonb NOT NULL CHECK (jsonb_typeof(entry) = 'object'),
    provenance jsonb CHECK (jsonb_typeof(provenance) = 'object'),
    published_release_id uuid REFERENCES grimoria.catalog_releases(id),
    created_by uuid NOT NULL REFERENCES grimoria.accounts(id),
    updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX homebrew_drafts_by_campaign
    ON grimoria.homebrew_drafts (campaign_id, updated_at DESC, id);

CREATE TABLE grimoria.catalog_entry_revelations (
    campaign_id uuid NOT NULL,
    account_id uuid NOT NULL,
    release_id uuid NOT NULL,
    entry_id text NOT NULL,
    membership_joined_at timestamptz NOT NULL,
    PRIMARY KEY (campaign_id, account_id, release_id, entry_id),
    FOREIGN KEY (campaign_id, account_id)
        REFERENCES grimoria.memberships(campaign_id, account_id) ON DELETE CASCADE,
    FOREIGN KEY (release_id, entry_id)
        REFERENCES grimoria.catalog_entries(release_id, entry_id)
);

-- Apply after selecting an authorized campaign release and checking membership.
-- A new membership epoch requires a new revelation, even for the same account.
CREATE FUNCTION grimoria.catalog_entry_visible(
    campaign uuid, account uuid, is_dm boolean, release uuid, entry text, visibility text
) RETURNS boolean LANGUAGE sql STABLE AS $$
    SELECT $3 OR $6 = 'public' OR EXISTS (
        SELECT 1 FROM grimoria.catalog_entry_revelations grant_row
        JOIN grimoria.memberships m USING (campaign_id, account_id)
        WHERE grant_row.campaign_id = $1 AND grant_row.account_id = $2
          AND grant_row.release_id = $4 AND grant_row.entry_id = $5
          AND m.revoked_at IS NULL AND m.joined_at = grant_row.membership_joined_at
    )
$$;

CREATE FUNCTION grimoria.catalog_visible_entries(campaign uuid, account uuid, is_dm boolean)
RETURNS SETOF grimoria.campaign_catalog_entries LANGUAGE sql STABLE AS $$
    SELECT e.* FROM grimoria.campaign_catalog_entries e
    WHERE e.campaign_id=$1
      AND grimoria.catalog_entry_visible($1,$2,$3,e.release_id,e.entry_id,e.visibility)
$$;
