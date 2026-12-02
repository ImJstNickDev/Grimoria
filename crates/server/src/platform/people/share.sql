WITH eligible AS MATERIALIZED (
    SELECT c.id AS character_id, m.account_id, m.joined_at
    FROM grimoria.characters c
    JOIN grimoria.memberships m ON (m.campaign_id, m.account_id) = (c.campaign_id, c.account_id)
        AND m.role = 'player' AND m.revoked_at IS NULL
    JOIN grimoria.accounts a ON a.id = m.account_id AND NOT a.suspended
    WHERE c.campaign_id = $1 AND c.status = 'active' AND c.account_id <> $5
        AND ($4::uuid IS NULL OR c.id = $4)
        AND NOT EXISTS (
            SELECT FROM grimoria.visible_character_disclosure_grants g
            WHERE g.campaign_id = $1 AND g.subject_character_id = $2
                AND g.field = $3 AND g.audience_character_id IS NOT DISTINCT FROM $4
                AND g.account_id = m.account_id
        )
), grant_row AS (
    INSERT INTO grimoria.character_disclosures
        (campaign_id, subject_character_id, field, audience_character_id, created_by, owner_joined_at)
    SELECT $1, $2, $3, $4, $5, $6
    WHERE EXISTS (SELECT FROM eligible)
    RETURNING id, created_at
), recipients AS (
    INSERT INTO grimoria.character_disclosure_recipients
        (campaign_id, disclosure_id, account_id, character_id, joined_at)
    SELECT $1, grant_row.id, e.account_id, e.character_id, e.joined_at
    FROM grant_row CROSS JOIN eligible e
    RETURNING account_id
)
SELECT grant_row.created_at, recipients.account_id
FROM grant_row CROSS JOIN recipients
ORDER BY recipients.account_id
