WITH encounter AS (
    SELECT id, campaign_id, session_id, ended_at
    FROM grimoria.combat_encounters
    WHERE campaign_id = $1 AND id = $2
), event_rows AS (
    (
        SELECT event.id, event.kind, event.occurred_at, event.actor_id,
            event.after_state - '_dmDetails' - 'encounterId' AS detail
        FROM encounter
        JOIN grimoria.game_events event ON event.campaign_id = encounter.campaign_id
        WHERE event.kind LIKE 'combat.%'
          AND event.after_state->>'encounterId' = $2::uuid::text
        ORDER BY event.occurred_at DESC, event.id DESC
        LIMIT $4
    )
    UNION ALL
    SELECT sheet.id, sheet.kind, sheet.occurred_at, sheet.actor_id,
        jsonb_build_object('participantId', p.participant_id, 'name', p.name,
            'before', sheet.before_state, 'after', sheet.after_state) AS detail
    FROM encounter
    JOIN grimoria.combat_character_participations p ON p.encounter_id = encounter.id
    CROSS JOIN LATERAL (
        SELECT event.id, event.kind, event.occurred_at, event.actor_id,
            event.before_state, event.after_state
        FROM grimoria.game_events event
        WHERE event.campaign_id = encounter.campaign_id
          AND event.session_id = encounter.session_id
          AND event.character_id = p.character_id
          AND event.occurred_at >= p.joined_at
          AND event.occurred_at < COALESCE(p.left_at, encounter.ended_at, 'infinity')
          AND event.kind IN (
              'hp.current_corrected', 'hp.maximum_corrected', 'hp.temporary_corrected',
              'hp.healed', 'hp.damaged', 'hp.temporary_granted', 'hp.rules_configured',
              'hp.death_save_recorded', 'hp.death_saves_corrected',
              'character.death.declare', 'character.death.reverse', 'character.death.finalize',
              'character.resource_spent', 'character.resource_recovered', 'character.resource_corrected',
              'character.resource_converted', 'character.resource_conversion_recovered',
              'character.inspiration_granted', 'character.inspiration_spent',
              'character.inspiration_assigned', 'character.inspiration_received',
              'character.inspiration_discarded'
          )
        ORDER BY event.occurred_at DESC, event.id DESC
        LIMIT $4
    ) sheet
)
SELECT jsonb_build_object('id',id,'kind',kind,'at',occurred_at,'detail',detail,'authorId',actor_id)
FROM event_rows
ORDER BY occurred_at DESC, id DESC
LIMIT 31 OFFSET $3
