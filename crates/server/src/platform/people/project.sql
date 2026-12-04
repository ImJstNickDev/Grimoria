WITH viewer AS (
    SELECT m.role
    FROM grimoria.memberships m
    JOIN grimoria.accounts a ON a.id = m.account_id AND NOT a.suspended
    WHERE m.campaign_id = $1 AND m.account_id = $2 AND m.revoked_at IS NULL
), grants AS (
    SELECT d.subject_character_id,
        bool_or(d.field = 'name') AS name,
        bool_or(d.field = 'class') AS class,
        bool_or(d.field = 'level') AS level,
        bool_or(d.field = 'illustration') AS illustration
    FROM grimoria.visible_character_disclosure_grants d
    WHERE d.campaign_id = $1 AND d.account_id = $2
    GROUP BY d.subject_character_id
)
SELECT m.account_id, m.role,
    CASE
        WHEN m.role = 'dm' OR p.mode IS NULL OR p.mode = 'account' THEN a.name
        WHEN p.mode = 'character' AND c.id IS NOT NULL AND (scope.full_sheet OR grants.name) THEN c.name
        ELSE COALESCE(p.alias, 'Personaggio')
    END AS display_name,
    CASE WHEN m.role = 'dm' OR scope.full_sheet THEN a.name END AS account_name,
    CASE WHEN scope.full_sheet THEN c.id END AS active_character_id,
    CASE WHEN scope.full_sheet OR grants.name THEN c.name END AS character_name,
    CASE WHEN scope.full_sheet OR grants.class
        THEN grimoria.character_identity_classes($1, c.id, $2, viewer.role = 'dm', sheet.build)
        END AS character_classes,
    CASE WHEN scope.full_sheet OR grants.level THEN grimoria.character_identity_level(sheet.state)
        END AS character_level,
    CASE WHEN scope.full_sheet OR grants.illustration
        THEN '/api/v1/campaigns/' || m.campaign_id::text || '/people/illustrations/' || illustration.token
        END AS character_illustration_url,
    CASE WHEN scope.full_sheet THEN illustration.focal_point END AS character_illustration_focus,
    grimoria.character_reveal_target(c.reveal_target_id, m.joined_at) AS reveal_target_id
FROM viewer
JOIN grimoria.memberships m ON m.campaign_id = $1 AND m.revoked_at IS NULL
JOIN grimoria.accounts a ON a.id = m.account_id AND NOT a.suspended
LEFT JOIN grimoria.public_identities p ON (p.campaign_id, p.account_id) = (m.campaign_id, m.account_id)
LEFT JOIN grimoria.characters c ON (c.campaign_id, c.account_id) = (m.campaign_id, m.account_id)
    AND c.status = 'active' AND m.role = 'player'
LEFT JOIN grants ON grants.subject_character_id = c.id
LEFT JOIN grimoria.character_sheets sheet ON sheet.character_id = c.id
LEFT JOIN grimoria.character_illustrations illustration
    ON (illustration.campaign_id, illustration.character_id) = (c.campaign_id, c.id)
    AND illustration.uploaded_by = c.account_id
CROSS JOIN LATERAL (
    SELECT viewer.role = 'dm' OR m.account_id = $2 AS full_sheet
) scope
ORDER BY m.role, m.account_id
