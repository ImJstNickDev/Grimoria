-- Reuse the same membership epoch rule for exact lookups and catalog scans.
CREATE FUNCTION grimoria.catalog_revealed_entries(campaign uuid, account uuid)
RETURNS TABLE (release_id uuid, entry_id text) LANGUAGE sql STABLE AS $$
    SELECT grant_row.release_id, grant_row.entry_id
    FROM grimoria.catalog_entry_revelations grant_row
    JOIN grimoria.memberships m USING (campaign_id, account_id)
    WHERE m.campaign_id=$1 AND m.account_id=$2
      AND m.revoked_at IS NULL AND m.joined_at=grant_row.membership_joined_at
$$;

CREATE OR REPLACE FUNCTION grimoria.catalog_entry_visible(
    campaign uuid, account uuid, is_dm boolean, release uuid, entry text, visibility text
) RETURNS boolean LANGUAGE sql STABLE AS $$
    SELECT $3 OR $6='public' OR EXISTS (
        SELECT FROM grimoria.catalog_revealed_entries($1,$2) grant_row
        WHERE (grant_row.release_id,grant_row.entry_id)=($4,$5)
    )
$$;

-- Evaluate the recipient's revelations as a set for this catalog scan.
CREATE OR REPLACE FUNCTION grimoria.catalog_visible_entries(campaign uuid, account uuid, is_dm boolean)
RETURNS SETOF grimoria.campaign_catalog_entries LANGUAGE sql STABLE AS $$
    SELECT e.* FROM grimoria.campaign_catalog_entries e
    WHERE e.campaign_id=$1 AND (
        $3 OR e.visibility='public' OR (e.release_id,e.entry_id) IN (
            SELECT release_id,entry_id FROM grimoria.catalog_revealed_entries($1,$2)
        )
    )
$$;
