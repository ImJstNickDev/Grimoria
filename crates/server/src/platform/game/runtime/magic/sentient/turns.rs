use super::*;

#[allow(clippy::too_many_arguments)]
pub(in crate::platform::game::runtime::magic) async fn after_wielder_cast(
    tx: &mut Tx<'_>,
    actor: &GameActor,
    intent: Uuid,
    campaign: Uuid,
    sheet: &LockedSheet,
    epoch: Uuid,
    session: Option<Uuid>,
    boundary: Option<(Uuid, i32)>,
    command: Uuid,
    selection: &Selection,
) -> Result<bool> {
    let Some(item_id) = selection.item_id.filter(|_| selection.mode == Mode::Item) else {
        return Ok(false);
    };
    let Some(item) = item(tx, campaign, sheet.character_id, item_id).await? else {
        return Ok(false);
    };
    let abilities = &item.definition["mechanics"]["data"][MARKER];
    let mut affects_concentration = false;
    for (index, data) in resources::rows(abilities).enumerate() {
        if data["trigger"] != "afterWielderCast" {
            continue;
        }
        let index = u8::try_from(index).map_err(|_| Problem::internal())?;
        let definition = definition(&item, index)?;
        if !available(&item, sheet.character_id, index, &definition) {
            continue;
        }
        let mut row = insert(
            tx,
            actor,
            &item,
            Intent {
                campaign,
                character: sheet.character_id,
                session,
                epoch,
                encounter: boundary.map(|value| value.0),
                parent: Some(intent),
                ability: index,
            },
            definition,
        )
        .await?;
        row.cast.start = boundary.map(|value| value.1);
        if row.cast.definition.concentration {
            start_item_concentration(
                tx,
                &Action {
                    campaign,
                    session,
                    actor,
                    command,
                },
                &row,
                row.cast.start,
            )
            .await?;
            affects_concentration = true;
        }
        save_cast(tx, &mut row).await?;
        ledger(
            tx,
            campaign,
            session,
            actor,
            sheet.character_id,
            command,
            "magic.sentient_cast",
            json!({"castId":row.id,"itemId":item_id,"parentCastId":intent,"turn":row.cast.start}),
        )
        .await?;
    }
    Ok(affects_concentration)
}

pub(in crate::platform) struct ItemTurn<'a> {
    pub campaign: Uuid,
    pub session: Uuid,
    pub encounter: Uuid,
    pub number: i32,
    pub members: &'a [(Uuid, Uuid)],
    pub boundary: Boundary,
    pub command: Uuid,
}

pub(in crate::platform) async fn sentient_turn(
    tx: &mut Tx<'_>,
    actor: &GameActor,
    turn: ItemTurn<'_>,
) -> Result<()> {
    let action = Action {
        campaign: turn.campaign,
        session: Some(turn.session),
        actor,
        command: turn.command,
    };
    let characters: Vec<_> = turn
        .members
        .iter()
        .map(|(character, _)| *character)
        .collect();
    if characters.is_empty() {
        return Ok(());
    }
    let query = format!(
        "SELECT {ROW} FROM grimoria.magic_casts WHERE campaign_id=$1 AND character_id=ANY($4)
        AND (status='confirmed' OR (status='prepared' AND session_id=$2 AND encounter_id=$3))
        AND preview ? 'sentientCasting' ORDER BY character_id,id"
    );
    let rows: Vec<Row> = sqlx::query_as(AssertSqlSafe(query))
        .bind(turn.campaign)
        .bind(turn.session)
        .bind(turn.encounter)
        .bind(&characters)
        .fetch_all(&mut **tx)
        .await?;
    let enabled = !rows
        .iter()
        .any(|row| row.cast.state == Lifecycle::Scheduled)
        || crate::platform::options::module_available_tx(tx, turn.campaign, "character-builder")
            .await?;
    for mut row in rows {
        let Some((_, member)) = turn
            .members
            .iter()
            .find(|(character, _)| *character == row.character_id)
        else {
            continue;
        };
        if row.cast.state == Lifecycle::Scheduled && turn.boundary == Boundary::Start {
            let (sheet, _) =
                lock_sheets(tx, turn.campaign, row.character_id, actor, None, true).await?;
            let item = item(tx, turn.campaign, row.character_id, row.cast.item_id).await?;
            let access = sheet.playable(tx).await?;
            let owner_epoch = sqlx::query_scalar::<_, time::OffsetDateTime>("SELECT m.joined_at
                FROM grimoria.memberships m JOIN grimoria.accounts a ON a.id=m.account_id
                WHERE m.campaign_id=$1 AND m.account_id=$2 AND m.revoked_at IS NULL AND NOT a.suspended")
                .bind(turn.campaign).bind(sheet.account_id).fetch_optional(&mut **tx).await?
                .map(|joined| crate::platform::game::membership_epoch(turn.campaign,sheet.account_id,joined));
            if let Some(mut item) = item.filter(|item| {
                available(
                    item,
                    row.character_id,
                    row.cast.ability,
                    &row.cast.definition,
                ) && resources::read_reference(&item.definition["reference"]).as_ref()
                    == Some(&row.cast.source)
            }) && access.active
                && access.alive
                && enabled
                && owner_epoch == Some(row.membership_epoch)
            {
                spend(
                    tx,
                    turn.campaign,
                    &mut item,
                    row.cast.ability,
                    &row.cast.definition,
                )
                .await?;
                let clock = concentration::rounds(&row.cast.duration_spec).map(|rounds| {
                    Duration::new(
                        turn.encounter,
                        *member,
                        Some(row.character_id),
                        Anchor::ActivatorReturn,
                        rounds,
                    )
                });
                activate(tx, &action, &mut row, clock, Some(turn.number)).await?;
            } else {
                row.cast.state = Lifecycle::Cancelled;
                save_cast(tx, &mut row).await?;
            }
        } else if row.cast.state == Lifecycle::Active {
            if row.cast.dismiss
                && row.encounter_id == Some(turn.encounter)
                && turn.boundary == Boundary::End
            {
                end(tx, &action, &mut row, "dismissed", Some(turn.number)).await?;
                continue;
            }
            match row.linked_effect(tx).await? {
                LinkedEffect::Active(clock) => {
                    if row.sync_linked_clock(clock) {
                        save_cast(tx, &mut row).await?
                    }
                    continue;
                }
                LinkedEffect::Ended => {
                    let elapsed =
                        row.cast.clock.as_mut().is_some_and(|clock| {
                            clock.tick(turn.encounter, *member, turn.boundary)
                        });
                    let reason = if elapsed { "elapsed" } else { "effectEnded" };
                    end(tx, &action, &mut row, reason, Some(turn.number)).await?;
                    continue;
                }
                LinkedEffect::Unlinked => (),
            }
            if let Some(clock) = row
                .cast
                .clock
                .as_mut()
                .filter(|clock| clock.matches(turn.encounter, *member, turn.boundary))
            {
                if clock.tick(turn.encounter, *member, turn.boundary) {
                    end(tx, &action, &mut row, "elapsed", Some(turn.number)).await?;
                } else {
                    save_cast(tx, &mut row).await?;
                }
            }
        }
    }
    Ok(())
}

pub(in crate::platform) async fn sentient_suspend(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    encounter: Uuid,
    character: Option<Uuid>,
) -> Result<()> {
    let query = format!(
        "SELECT {ROW} FROM grimoria.magic_casts WHERE campaign_id=$1 AND encounter_id=$2
        AND ($3::uuid IS NULL OR character_id=$3) AND status IN ('prepared','confirmed')
        AND preview ? 'sentientCasting' ORDER BY character_id,id FOR UPDATE"
    );
    let rows: Vec<Row> = sqlx::query_as(AssertSqlSafe(query))
        .bind(campaign)
        .bind(encounter)
        .bind(character)
        .fetch_all(&mut **tx)
        .await?;
    let mut changed = false;
    for mut row in rows {
        if row.cast.state == Lifecycle::Scheduled {
            row.cast.state = Lifecycle::Cancelled;
        } else if row.cast.state == Lifecycle::Active {
            let Some(clock) = row.cast.clock.as_mut() else {
                continue;
            };
            if !clock.suspend(encounter) {
                continue;
            }
            row.cast.dismiss = false;
        } else {
            continue;
        }
        save_cast(tx, &mut row).await?;
        changed = true;
    }
    if changed {
        events::changed_for_dms(tx, campaign, "magic.changed").await?
    }
    Ok(())
}
