use super::*;

pub(super) fn projection(row: &Row, dm: bool) -> Value {
    let cast = &row.cast.0;
    let mut view = json!({
        "id":row.id, "castRevision":row.revision,"wielderId":row.character_id,
        "caster":{"kind":"item","id":cast.item_id,"source":cast.source,"name":cast.item_name},
        "controller":"dm","spell":cast.spell,"spellName":cast.spell_name,
        "saveDc":cast.definition.save_dc,"saveAbility":cast.save_ability,"state":cast.state,
        "duration":cast.duration_spec,"clock":cast.clock.as_ref().map(|clock| clock.view(false)),"concentration":cast.definition.concentration && cast.state == Lifecycle::Active,
        "outcome":cast.outcome,"endReason": cast.end_reason
    });
    if dm {
        view["parentCastId"] = json!(cast.parent_cast);
        view["ability"] = json!(cast.ability);
        view["dismissScheduled"] = json!(cast.dismiss);
        view["endsAtTurnEnd"] = json!(cast.definition.ends_at_turn_end);
        view["rollId"] = json!(cast.roll_id);
        let mut causes = cast.definition.end_events.clone();
        if cast.definition.concentration && !causes.contains(&EndCause::ConcentrationLost) {
            causes.push(EndCause::ConcentrationLost);
        }
        causes.push(EndCause::Dispelled);
        view["endEvents"] = json!(causes);
        view["startTurn"] = json!(cast.start);
        view["startEncounterId"] = json!(cast.start_encounter);
        view["endTurn"] = json!(cast.end);
    }
    view
}

pub(super) async fn view(
    State(pool): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<Value>> {
    let (mut tx, actor) = context(&pool, &headers, campaign).await?;
    let (sheet, _) = lock_sheets(&mut tx, campaign, character, &actor, None, false).await?;
    let epoch = owner_epoch(&mut tx, campaign, &sheet).await?;
    let session = live_session(&mut tx, campaign).await?;
    let query = format!("SELECT {ROW} FROM grimoria.magic_casts c WHERE campaign_id=$1 AND character_id=$2
        AND membership_epoch=$3 AND preview ? 'sentientCasting' AND (session_id IS NOT DISTINCT FROM $4 OR status='confirmed')
        AND ($5 OR (status IN ('confirmed','resolved') AND preview #>> '{{sentientCasting,definition,audience}}'='wielder'
          AND COALESCE(preview #>> '{{sentientCasting,outcome,succeeded}}','false')='false'
          AND EXISTS (SELECT FROM grimoria.inventory_items i WHERE i.campaign_id=$1 AND i.character_id=$2
            AND i.id=(c.preview #>> '{{sentientCasting,itemId}}')::uuid AND i.quantity>0)
          AND EXISTS (SELECT FROM grimoria.catalog_entry_details e
            WHERE e.release_id=c.spell_release_id AND e.entry_id=c.selection #>> '{{spell,entryId}}'
            AND grimoria.catalog_entry_visible($1,$6,false,e.release_id,e.entry_id,e.visibility)
            AND NOT EXISTS (SELECT FROM grimoria.campaign_catalog_entries p WHERE p.campaign_id=$1
                AND p.entry_id=e.entry_id AND NOT grimoria.catalog_entry_visible($1,$6,false,p.release_id,p.entry_id,p.visibility)))))
        ORDER BY updated_at DESC LIMIT 100");
    let rows: Vec<Row> = sqlx::query_as(AssertSqlSafe(query))
        .bind(campaign)
        .bind(character)
        .bind(epoch)
        .bind(session)
        .bind(actor.is_dm)
        .bind(actor.account_id)
        .fetch_all(&mut *tx)
        .await?;
    let mut casts = Vec::new();
    let owned = inventory::items(&mut tx, campaign, character).await?;
    for mut row in rows {
        match row.linked_effect(&mut tx).await? {
            LinkedEffect::Unlinked => (),
            LinkedEffect::Active(clock) => {
                row.sync_linked_clock(clock);
            }
            LinkedEffect::Ended => {
                row.cast.state = Lifecycle::Ended;
                row.cast.end_reason = Some("effectEnded".to_owned());
            }
        }
        let mut detail = projection(&row, actor.is_dm);
        if actor.is_dm
            && let Some(roll) = row.cast.roll_id
        {
            detail["recordedTotal"] = json!(
                crate::platform::narrative_rolls::answered_item_save_total(
                    &mut tx, campaign, character, roll,
                )
                .await?
            );
        }
        if !actor.is_dm {
            let Some(item) = owned.iter().find(|item| item.id == row.cast.item_id) else {
                continue;
            };
            if !inventory::definition_visible(&mut tx, campaign, &actor, item).await?
                || !inventory::has_property_access(
                    &mut tx,
                    campaign,
                    &actor,
                    item,
                    inventory::Field::Reference,
                )
                .await?
            {
                continue;
            }
            detail["caster"]["name"] =
                inventory::view_item(&mut tx, campaign, &actor, item).await?["name"].clone();
        }
        casts.push(detail);
    }
    let mut items = Vec::new();
    if actor.is_dm {
        for item in owned {
            let choices = &item.definition["mechanics"]["data"][MARKER];
            if choices.is_array()
                && inventory::definition_visible(&mut tx, campaign, &actor, &item).await?
            {
                let mut abilities = Vec::new();
                for (index, _) in resources::rows(choices).enumerate() {
                    let index = u8::try_from(index).map_err(|_| Problem::internal())?;
                    let ability = definition(&item, index)?;
                    let (_, spell) = spell(&mut tx, campaign, &actor, &item, index).await?;
                    let pending = casts.iter().any(|cast| {
                        cast["caster"]["id"] == json!(item.id)
                            && cast["ability"] == index
                            && matches!(cast["state"].as_str(), Some("scheduled" | "pendingSave"))
                    });
                    abilities.push(json!({"index":index,"spellName":spell.name,"trigger":ability.trigger,
                        "available":!pending && available(&item,character,index,&ability),"oncePerDawn":ability.once_per_dawn}));
                }
                let name =
                    inventory::view_item(&mut tx, campaign, &actor, &item).await?["name"].clone();
                items.push(
                    json!({"itemId":item.id,"itemRevision":item.revision,"abilities":abilities,"name":name,
                    "attuned":item.runtime["attuned"],"equipped":item.runtime["equipped"],
                    "spent":item.runtime["sentientSpent"],"control":item.runtime["sentientControl"],
                    "controlDc":item.definition.pointer("/mechanics/data/sentientControl/saveDc"),
                    "dawnOccurrence":item.runtime["sentientDawn"]}),
                );
            }
        }
    }
    let combat = if actor.is_dm {
        AbilityCombat::read(&mut tx, campaign, character, &actor, false).await?
    } else {
        None
    };
    tx.commit().await?;
    Ok(Json(
        json!({"casts":casts,"items":items,"revision":sheet.revision,
        "membershipEpoch":actor.membership_epoch,"sessionId":session,"expectedTurn":combat.as_ref().map(AbilityCombat::turn),
        "currentWielderTurn":combat.as_ref().and_then(AbilityCombat::own_cast_round).is_some(),
        "combatRunning":combat.as_ref().and_then(AbilityCombat::casting_boundary).is_some()}),
    ))
}
