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
