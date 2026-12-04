 FROM grimoria.notifications n JOIN grimoria.memberships m
    ON m.campaign_id=n.campaign_id AND m.account_id=n.recipient_id AND m.joined_at=n.recipient_joined_at AND m.role=n.recipient_role
    WHERE n.campaign_id=$1 AND n.recipient_id=$2 AND m.revoked_at IS NULL AND n.target_kind IS NOT NULL
    AND (n.deadline IS NULL OR n.deadline>now())
    AND (n.character_id IS NULL OR EXISTS (SELECT 1 FROM grimoria.characters c WHERE c.id=n.character_id
        AND c.campaign_id=n.campaign_id AND c.status='active' AND (m.role='dm' OR c.account_id=m.account_id)))
    AND (n.target_kind<>'chat' OR EXISTS (
        SELECT FROM grimoria.narrative_messages msg
        JOIN grimoria.memberships player ON (player.campaign_id,player.account_id,player.joined_at)
            = (msg.campaign_id,msg.player_id,msg.player_joined_at)
        JOIN grimoria.accounts account ON account.id=player.account_id AND NOT account.suspended
        WHERE (msg.id,msg.campaign_id,msg.player_id)=(n.chat_message_id,n.campaign_id,n.target_id)
           AND msg.revoked_at IS NULL AND player.role='player' AND player.revoked_at IS NULL
    ))
    AND (n.target_kind<>'experience' OR EXISTS (
        SELECT FROM grimoria.narrative_run_audience p WHERE (p.run_id,p.account_id)=(n.target_id,n.recipient_id) AND p.prompt IS NOT NULL
    ))
    AND (n.target_kind<>'roll' OR NOT EXISTS (
        SELECT FROM grimoria.narrative_roll_targets t JOIN grimoria.narrative_rolls r ON r.id=t.roll_id
        LEFT JOIN grimoria.concentration_checks q USING(roll_id,character_id)
        LEFT JOIN grimoria.character_concentrations focus
          ON (focus.campaign_id,focus.character_id,focus.id)=(q.campaign_id,q.character_id,q.concentration_id)
        WHERE (t.roll_id,t.character_id)=(n.target_id,n.character_id)
          AND ((t.effect_save IS NOT NULL
                AND NOT grimoria.effect_save_active(t.campaign_id,t.character_id,r.session_id,t.effect_save))
            OR (r.attack_context IS NOT NULL AND r.session_id IS DISTINCT FROM (
                SELECT id FROM grimoria.game_sessions
                WHERE campaign_id=n.campaign_id AND ended_at IS NULL))
            OR (q.roll_id IS NOT NULL AND (focus.ended_at IS NOT NULL OR r.session_id IS DISTINCT FROM (
                SELECT id FROM grimoria.game_sessions
                WHERE campaign_id=n.campaign_id AND ended_at IS NULL))))
    ))
    AND (($4 AND n.target_kind NOT IN ('inventoryOffer','magicCast','spellReaction','damageReaction'))
        OR ($5 AND n.target_kind IN ('inventoryOffer','magicCast','spellReaction','damageReaction')))
    AND (n.target_kind<>'magicCast' OR (m.role='dm' AND EXISTS (
        SELECT FROM grimoria.magic_casts c WHERE c.id=n.target_id AND c.campaign_id=n.campaign_id
        AND c.status IN ('announced','casting','delayed','confirmed','resolved','interrupted')
        AND c.session_id IS NOT DISTINCT FROM (SELECT id FROM grimoria.game_sessions WHERE campaign_id=n.campaign_id AND ended_at IS NULL))))
    AND (n.target_kind<>'spellReaction' OR EXISTS (
        SELECT FROM grimoria.spell_reactions r
        JOIN grimoria.game_sessions s ON s.id=r.session_id AND s.ended_at IS NULL
        JOIN grimoria.character_sheets sheet ON (sheet.campaign_id,sheet.character_id)=(r.campaign_id,r.character_id)
        WHERE (r.campaign_id,r.id,r.character_id)=(n.campaign_id,n.target_id,n.character_id)
        AND r.status='pending' AND sheet.revision=r.sheet_revision AND r.expires_at>now()
        AND (r.origin_cast_id IS NULL OR EXISTS (SELECT FROM grimoria.magic_casts c WHERE c.id=r.origin_cast_id AND c.revision=r.origin_revision AND c.status IN ('announced','casting')))
        AND (r.turn_context->'turn'='null'::jsonb AND NOT EXISTS (
            SELECT FROM grimoria.combat_encounters e CROSS JOIN LATERAL jsonb_array_elements(e.state->'participants') AS participant
            WHERE e.campaign_id=r.campaign_id AND e.ended_at IS NULL AND participant->>'characterId'=r.character_id::text)
        OR EXISTS (SELECT FROM grimoria.combat_encounters e CROSS JOIN LATERAL jsonb_array_elements(e.state->'participants') AS participant
            WHERE e.campaign_id=r.campaign_id AND e.session_id=r.session_id AND e.ended_at IS NULL
            AND e.id::text=r.turn_context#>>'{boundary,0}' AND e.state->>'phase'='running'
            AND e.state->>'frontier'=e.state->>'cursor' AND e.state->>'frontier'=r.turn_context#>>'{boundary,1}'
            AND participant->>'id'=r.turn_context#>>'{turn,participantId}' AND COALESCE(participant#>>'{ruleEconomy,revision}','0')=r.turn_context#>>'{turn,actionRevision}'))))
    AND (n.target_kind<>'damageReaction' OR EXISTS (
        SELECT FROM grimoria.damage_reactions r
        JOIN grimoria.game_sessions s ON s.id=r.session_id AND s.ended_at IS NULL
        JOIN grimoria.character_sheets sheet ON (sheet.campaign_id,sheet.character_id)=(r.campaign_id,r.character_id)
        JOIN grimoria.combat_encounters e ON e.campaign_id=r.campaign_id AND e.session_id=r.session_id
          AND e.ended_at IS NULL AND e.id::text=r.request#>>'{boundary,0}'
          AND e.state->>'phase'='running' AND e.state->>'frontier'=e.state->>'cursor'
          AND e.state->>'frontier'=r.request#>>'{boundary,1}'
        WHERE (r.campaign_id,r.id,r.character_id)=(n.campaign_id,n.target_id,n.character_id)
        AND r.status='pending' AND sheet.revision=r.sheet_revision AND r.expires_at>now()
        AND EXISTS(SELECT FROM jsonb_array_elements(e.state->'participants') AS participant
            WHERE participant->>'id'=r.request#>>'{turn,participantId}'
              AND COALESCE(participant#>>'{ruleEconomy,revision}','0')=r.request#>>'{turn,actionRevision}')))
    AND (n.target_kind<>'inventoryOffer' OR EXISTS (
        SELECT FROM grimoria.inventory_offers o
        JOIN grimoria.characters sender ON (sender.campaign_id,sender.id)=(o.campaign_id,o.sender_character_id)
        JOIN grimoria.memberships source ON (source.campaign_id,source.account_id)=(sender.campaign_id,sender.account_id)
        JOIN grimoria.accounts a ON a.id=source.account_id AND NOT a.suspended
        WHERE (o.campaign_id,o.id,o.recipient_character_id,o.recipient_joined_at)
              =(n.campaign_id,n.target_id,n.character_id,n.recipient_joined_at)
          AND o.status='pending' AND sender.status='active'
          AND source.role='player' AND source.revoked_at IS NULL AND source.joined_at=o.sender_joined_at
    ))
