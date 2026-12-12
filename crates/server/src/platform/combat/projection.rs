use super::{model::*, *};
use std::collections::{BTreeMap, HashMap};

pub(super) struct Viewer {
    pub account: Uuid,
    pub character: Uuid,
    pub epoch: Uuid,
}
pub(super) async fn viewers(tx: &mut Tx<'_>, campaign: Uuid) -> Result<Vec<Viewer>> {
    let rows:Vec<(Uuid,Uuid,time::OffsetDateTime)>=sqlx::query_as("SELECT m.account_id,c.id,m.joined_at FROM grimoria.memberships m JOIN grimoria.accounts a ON a.id=m.account_id JOIN grimoria.characters c ON (c.campaign_id,c.account_id)=(m.campaign_id,m.account_id) WHERE m.campaign_id=$1 AND m.role='player' AND m.revoked_at IS NULL AND NOT a.suspended AND c.status='active'").bind(campaign).fetch_all(&mut **tx).await?;
    Ok(rows
        .into_iter()
        .map(|(account, character, joined)| Viewer {
            account,
            character,
            epoch: game::membership_epoch(campaign, account, joined),
        })
        .collect())
}
pub(super) fn enrolled(s: &Stored, v: &Viewer) -> bool {
    s.enc.participants.iter().any(|p| {
        uid(p, "characterId") == Some(v.character)
            && uid(p, "epoch") == Some(v.epoch)
            && uid(p, "account") == Some(v.account)
    })
}
pub(super) fn owns(s: &Stored, p: &Value, v: &Viewer) -> bool {
    uid(p, "characterId") == Some(v.character) || s.controller(p) == Some(v.character)
}
fn health(p: &Value) -> Option<&'static str> {
    if p["visibility"]["death"] == true && p["dead"] == true {
        return Some("Morto");
    }
    if p["visibility"]["health"] != true {
        return None;
    }
    let (hp, max) = (p["hp"].as_i64()?, p["maxHp"].as_i64()?);
    let (hp, max) = if hp == 0 {
        (
            p["lastObservedHealth"]["hp"].as_i64()?,
            p["lastObservedHealth"]["maxHp"].as_i64()?,
        )
    } else {
        (hp, max)
    };
    if hp <= 0 || max <= 0 {
        None
    } else if hp * 3 > max * 2 {
        Some("In salute")
    } else if hp * 3 > max {
        Some("Ferito")
    } else {
        Some("Morente")
    }
}
// This compact projection also decides whether a recipient needs an outbox event.
// Private counters and encounter revisions must never reveal omitted turns.
pub(super) fn player(s: &Stored, v: &Viewer, names: &BTreeMap<Uuid, String>) -> Value {
    if !enrolled(s, v) || s.enc.phase == Phase::Concluded {
        return Value::Null;
    }
    let mut participants = Vec::new();
    let mut rows = Vec::new();
    let mut disclosed_names = BTreeMap::new();
    let by_id: HashMap<_, _> = s
        .enc
        .participants
        .iter()
        .filter_map(|p| uid(p, "id").map(|id| (id, p)))
        .collect();
    for row in &s.enc.rows {
        let mut members = Vec::new();
        let mut labels = Vec::new();
        for pid in &row.members {
            let Some(&p) = by_id.get(pid) else { continue };
            let own = owns(s, p, v);
            let pc = uid(p, "characterId").is_some();
            let discovered = match s.enc.mode {
                Mode::Public => true,
                Mode::Discover => s.enc.discovered.contains(pid),
                Mode::Hidden => false,
            };
            let visible = own || (p["visibility"]["initiative"] == true && (pc || discovered));
            if !visible {
                continue;
            }
            if !super::suppression::present(p) {
                continue;
            }
            let identity = own || p["visibility"]["identity"] == true;
            let name = if !identity {
                json!("Creatura")
            } else if own {
                p["name"].clone()
            } else if pc {
                names
                    .get(&uid(p, "account").unwrap_or_default())
                    .map(|n| json!(n))
                    .unwrap_or(json!("Personaggio"))
            } else {
                p["name"].clone()
            };
            let kind = if identity {
                p["kind"].as_str().unwrap_or("creature")
            } else {
                "creature"
            };
            if identity
                && !s.enc.help.is_empty()
                && let Some(label) = name.as_str()
            {
                disclosed_names.insert(*pid, label.to_owned());
            }
            // Commands use the durable ID only for a controlled participant. Other viewers
            // receive an unrelated ID per encounter, including for a returning creature.
            let projected_id = if own {
                *pid
            } else {
                uid(p, "presentationId").unwrap_or(*pid)
            };
            let mut item = json!({"id":projected_id, "name":name, "rowId":row.id, "kind":kind});
            if s.enc.phase == Phase::Running {
                item["turnActive"] = json!(s.is_acting(*pid));
            }
            if own {
                item["own"] = json!(true);
                if super::mounted::mount_of(s, *pid).is_some() {
                    item["mounted"] = json!(true);
                }
                if pc {
                    item["characterId"] = json!(v.character);
                } else {
                    item["controller"] = json!(v.character);
                    if p["summonCanDismiss"] == true {
                        item["summonCanDismiss"] = json!(true);
                    }
                    if let Some(focus) = super::creature_focus::view(p, false) {
                        item["concentration"] = focus;
                    }
                }
                // Used for comparison; replaced by computed economy on reads.
                item["actionRevision"] = json!(rules::action_revision(p));
                let webs = super::webs::view(p, false, None);
                if !webs.is_empty() {
                    item["webs"] = json!(webs);
                }
            }
            if !pc {
                if p["visibility"]["creatureType"] == true
                    && let Some(kind) = p.pointer("/statBlock/type").and_then(Value::as_str)
                {
                    item["creatureType"] = json!(kind);
                }
                if let Some(h) = health(p) {
                    item["health"] = json!(h);
                }
                if p["visibility"]["conditions"] == true && !s.is_object(*pid) {
                    item["conditions"] = json!(rules::condition_names(p));
                }
            }
            labels.push(name.as_str().unwrap_or("Creatura").to_owned());
            members.push(projected_id);
            participants.push(item);
        }
        if members.is_empty() {
            continue;
        }
        // Group labels are DM notes unless every listed identity is disclosed.
        let name = if labels.len() == 1 {
            labels[0].clone()
        } else {
            format!("{} · {}", labels[0], labels.len())
        };
        rows.push(json!({"id":row.id,"name":name,"total":row.total,"members":members}));
    }
    if !s.enc.help.is_empty() {
        for item in participants.iter_mut().filter(|item| item["own"] == true) {
            if let Some(id) = uid(item, "id") {
                let benefits = help::for_participant(&s.enc, id, &disclosed_names);
                if !benefits.is_empty() {
                    item["help"] = json!(benefits);
                }
            }
        }
    }
    let current = s.enc.current_row.filter(|id| {
        participants
            .iter()
            .any(|p| p["turnActive"] == true && uid(p, "rowId") == Some(*id))
    });
    json!({"id":s.enc.id,"title":"Combattimento","phase":s.enc.phase,"mode":s.enc.mode,"round":s.enc.round,"currentRow":current,"participants":participants,"rows":rows})
}
pub(super) async fn notify(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    before: Option<&Stored>,
    after: Option<&Stored>,
) -> Result<()> {
    let closed = before.is_some() && after.is_none_or(|s| s.enc.phase == Phase::Concluded);
    events::changed_for_dms(
        tx,
        campaign,
        if closed {
            "combat.library"
        } else {
            "combat.changed"
        },
    )
    .await?;
    let before_help = before.map(|s| s.enc.help.as_slice()).unwrap_or_default();
    let after_help = after.map(|s| s.enc.help.as_slice()).unwrap_or_default();
    if before_help != after_help {
        events::changed_for_dms(tx, campaign, "narrative.rolls").await?;
    }
    let empty = BTreeMap::new();
    for v in viewers(tx, campaign).await? {
        let a = before.map(|s| player(s, &v, &empty)).unwrap_or(Value::Null);
        let b = after.map(|s| player(s, &v, &empty)).unwrap_or(Value::Null);
        if a != b {
            events::changed_for(tx, campaign, v.account, "combat.changed").await?;
        }
        let authorized_help = |state: &Value| -> Vec<Value> {
            state["participants"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|p| p.get("help").cloned())
                .collect()
        };
        if authorized_help(&a) != authorized_help(&b) {
            events::changed_for(tx, campaign, v.account, "narrative.rolls").await?;
        }
    }
    Ok(())
}
pub(super) async fn history(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    id: Uuid,
    offset: i64,
) -> Result<Vec<Value>> {
    Ok(sqlx::query_scalar(include_str!("history.sql"))
        .bind(campaign)
        .bind(id)
        .bind(offset)
        .bind(offset.saturating_add(31))
        .fetch_all(&mut **tx)
        .await?)
}
pub(super) async fn read(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    s: &Stored,
    include_mechanics: bool,
) -> Result<Value> {
    let ctx = s.context(scope);
    if scope.actor.is_dm {
        let classic_grapple = if include_mechanics && s.enc.active_visit() {
            super::grapples::classic::sources(tx, &ctx).await?
        } else {
            Vec::new()
        };
        let mut ps = s.enc.participants.clone();
        for p in &mut ps {
            if let Some(controller) = s.controller(p) {
                p["controller"] = json!(controller);
            }
            let fields = if include_mechanics {
                rules::project(tx, &ctx, p, true).await?
            } else {
                Value::Null
            };
            if include_mechanics
                && let Some(actions) = creature_actions::view(&s.enc, p, &fields["economy"])?
            {
                p["creatureActions"] = actions;
            }
            if let Some(advancement) = super::survivor_advancement::view(p)? {
                p["survivorAdvancement"] = advancement;
            }
            if let Some(talents) = super::survivor_talents::view(p)? {
                p["survivorTalents"] = talents;
            }
            if include_mechanics && let Some(focus) = super::creature_focus::view(p, true) {
                p["concentration"] = focus;
            }
            if include_mechanics && let Some(cone) = super::creature_cones::view(tx, s, p).await? {
                p["antimagicCone"] = cone;
            }
            if include_mechanics
                && let Some(sphere) = creature_sphere::view(&s.enc, p, &fields["economy"])?
            {
                p["creatureSphere"] = sphere;
            }
            if include_mechanics {
                let grips = super::grapples::view(tx, &ctx, &s.enc, p).await?;
                if !grips.is_empty() {
                    p["grapples"] = json!(grips);
                }
                if !classic_grapple.is_empty() {
                    p["classicGrapple"] = super::grapples::classic::view(
                        tx,
                        &ctx,
                        p,
                        &fields["effects"],
                        &classic_grapple,
                    )
                    .await?;
                }
                if !game::transformation::object::is_effective(p) {
                    let conditions =
                        game::effects::attacks::Conditions::read(p.get("ruleEffects"))?;
                    if conditions.typed_attacks_against_advantage() {
                        p["typedHitAttacksAgainstAdvantage"] = json!(true);
                    }
                    if conditions.typed_attack_disadvantage() {
                        p["typedHitAttackDisadvantage"] = json!(true);
                    }
                }
            }
            let webs = super::webs::view(p, true, fields.get("effects"));
            if !webs.is_empty() {
                p["webs"] = json!(webs);
            }
            for key in [
                "epoch",
                "account",
                "ruleEconomy",
                "ruleEffects",
                "creatureActionState",
                super::creature_movement::WALK_OVERRIDE,
                super::damage_reactions::STATE,
                super::typed_hit_feats::STATE,
                "creatureConcentration",
                super::survivor_advancement::LEVEL,
                super::survivor_talents::STATE,
                creature_sphere::STATE_KEY,
                creature_actions::TEMPORARY_DURATION,
                creature_actions::TEMPORARY_ORIGIN,
                super::webs::WEBS,
                super::grapples::LINKS,
                super::grapples::classic::ATTEMPT,
            ] {
                p.as_object_mut().unwrap().remove(key);
            }
            super::suppression::hide_positions(p)?;
            game::transformation::creature::project(p)?;
            if let Some(fields) = fields.as_object() {
                p.as_object_mut().unwrap().extend(fields.clone());
            }
        }
        let suppression_sources =
            game::effects::suppression::source_views(tx, scope.campaign, scope.actor).await?;
        let mut log = history(tx, scope.campaign, s.enc.id, 0).await?;
        log.truncate(30);
        let suspended: Vec<Value> = if s.enc.phase == Phase::Concluded {
            sqlx::query_scalar("SELECT jsonb_build_object('id',participant_id,'name',state->>'name','kind',state->>'kind',
                'hp',state->'hp','maxHp',state->'maxHp') FROM grimoria.combat_creature_suspensions WHERE encounter_id=$1")
                .bind(s.enc.id).fetch_all(&mut **tx).await?
        } else {
            Vec::new()
        };
        let helps = &s.enc.help;
        let help_sources = if include_mechanics && s.enc.phase == Phase::Running {
            help::sources(tx, scope).await?
        } else {
            Vec::new()
        };
        let legendary_ends: Vec<_> = if include_mechanics {
            creature_actions::eligible_ends(&s.enc)?
                .into_iter()
                .filter_map(|id| {
                    let member = s.enc.participant(id).ok()?;
                    (!s.is_object(id)).then_some(json!({"id":id,"name":member["name"]}))
                })
                .collect()
        } else {
            Vec::new()
        };
        let legendary_window = s.enc.legendary_window.as_ref()
            .filter(|_| include_mechanics && s.enc.active_visit()).map(|window| {
                let member = s.enc.participant(window.participant).ok();
                json!({"id":window.id,"participantId":window.participant,"name":member.and_then(|m| m["name"].as_str())})
            });
        let creature_action_damage = if include_mechanics {
            super::creature_action_results::pending(tx, s.enc.id).await?
        } else {
            Vec::new()
        };
        let retaliations = if include_mechanics {
            super::retaliations::pending(tx, s).await?
        } else {
            Vec::new()
        };
        let hit_reactions = if include_mechanics {
            super::hit_reactions::pending(tx, s, &ctx, &ps).await?
        } else {
            Vec::new()
        };
        let retaliation_targets: Vec<_> = ps
            .iter()
            .filter(|p| p["creatureActions"]["retaliationCanUseMeleeHit"] == true)
            .filter_map(|p| uid(p, "id"))
            .collect();
        let feat_targets: Vec<_> = ps
            .iter()
            .filter(|p| include_mechanics && uid(p, "characterId").is_none())
            .filter_map(|p| uid(p, "id"))
            .collect();
        let mut unapplied_hits =
            super::retaliations::unapplied_hits(tx, &ctx, &retaliation_targets, &feat_targets)
                .await?;
        super::typed_hit_feats::annotate_attacks(
            tx,
            &ctx,
            &s.enc.participants,
            &mut unapplied_hits,
        )
        .await?;
        let item_attack_replacements = if include_mechanics && s.enc.phase != Phase::Concluded {
            super::item_attack_replacement::projection(tx, scope, s).await?
        } else {
            Value::Null
        };
        let item_cleansing = if include_mechanics && ctx.running {
            super::item_cleansing::projection(tx, scope, &ctx, &ps).await?
        } else {
            Vec::new()
        };
        let mut result = json!({"itemAttackReplacements":item_attack_replacements,"itemConditionCleansing":item_cleansing,"hitReactions":hit_reactions,"retaliations":retaliations,"retaliationAttackRolls":unapplied_hits,"suspendedCreatures":suspended,"id":s.enc.id,"revision":s.revision,"legendaryEnds":legendary_ends,"legendaryWindow":legendary_window,"helpSources":help_sources,"help":helps,"definitionId":s.definition,"definitionRevision":s.definition_revision,"title":s.enc.title,"notes":s.enc.notes,"phase":s.enc.phase,"mode":s.enc.mode,"round":s.enc.round,"currentRow":s.enc.current_row,"participants":ps,"rows":s.enc.rows,"log":log,"rollId":s.roll,"suppressionSources":suppression_sources,"creatureActionDamage":creature_action_damage});
        if !classic_grapple.is_empty() {
            result["classicGrappleSources"] = json!(classic_grapple);
        }
        if !s.enc.scene_choices.is_empty() {
            result["sceneChoices"] = json!(s.enc.scene_choices);
        }
        let creation = created_objects::projection(tx, scope, s, include_mechanics).await?;
        if creation["casts"]
            .as_array()
            .is_some_and(|rows| !rows.is_empty())
            || creation["objects"]
                .as_array()
                .is_some_and(|rows| !rows.is_empty())
        {
            result["createdObjects"] = creation;
        }
        if include_mechanics && !s.enc.vehicles.is_empty() {
            result["vehicles"] = json!(s.enc.vehicles);
        }
        if include_mechanics && !s.enc.mounted.is_empty() {
            result["mounted"] = json!(
                s.enc
                    .mounted
                    .iter()
                    .filter_map(|(rider, _)| {
                        super::mounted::mount_of(s, *rider)
                            .map(|mount| json!({"riderId":rider,"mountId":mount}))
                    })
                    .collect::<Vec<_>>()
            );
        }
        if include_mechanics && s.enc.active_visit() && !s.enc.sphere_ends.is_empty() {
            result["creatureSphereEnds"] = json!(creature_sphere::end_views(&s.enc));
        }
        if include_mechanics && s.enc.phase != Phase::Concluded {
            result["boundCreatureCalls"] =
                super::bound_creature_calls::projection(tx, scope, s, None).await?;
        }
        return Ok(result);
    }
    let cid:Option<Uuid>=sqlx::query_scalar("SELECT id FROM grimoria.characters WHERE campaign_id=$1 AND account_id=$2 AND status='active'").bind(scope.campaign).bind(scope.actor.account_id).fetch_optional(&mut **tx).await?;
    let Some(character) = cid else {
        return Ok(Value::Null);
    };
    let v = Viewer {
        account: scope.actor.account_id,
        epoch: scope.actor.membership_epoch,
        character,
    };
    if !enrolled(s, &v) {
        return Ok(Value::Null);
    }
    let people = sqlx::query_as::<_, super::super::people::PersonView>(include_str!(
        "../people/project.sql"
    ))
    .bind(scope.campaign)
    .bind(v.account)
    .fetch_all(&mut **tx)
    .await?;
    let names = people
        .into_iter()
        .map(|p| (p.account_id, p.character_name.unwrap_or(p.display_name)))
        .collect();
    let mut result = player(s, &v, &names);
    if include_mechanics {
        result["boundCreatureCalls"] =
            super::bound_creature_calls::projection(tx, scope, s, Some(&v)).await?;
    }
    if let Some(ps) = result["participants"].as_array_mut() {
        for item in ps.iter_mut().filter(|p| p["own"] == true) {
            let p = s.enc.participant(required(item, "id")?)?;
            let fields = rules::project(tx, &ctx, p, true).await?;
            // Never project a creature's private stat block or raw defenses to its controller.
            if let Some(e) = fields.get("economy") {
                item["economy"] = e.clone();
            }
            if let Some(exit) = fields.get("formExit") {
                item["formExit"] = exit.clone();
            }
            if item.get("webs").is_some() {
                item["webs"] = json!(super::webs::view(p, false, fields.get("effects")));
            }
        }
    }
    if let Some(roll) = s.roll
        && s.enc.phase == Phase::Initiative
    {
        let pending:bool=sqlx::query_scalar("SELECT EXISTS(SELECT FROM grimoria.narrative_roll_targets WHERE roll_id=$1 AND character_id=$2 AND status='pending' AND joined_at=$3)").bind(roll).bind(character).bind(scope.actor.joined_at).fetch_one(&mut **tx).await?;
        if pending {
            result["rollId"] = json!(roll);
        }
    }
    Ok(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn thresholds_use_exact_thirds_and_do_not_announce_death() {
        for (hp, h) in [
            (36, Some("In salute")),
            (25, Some("In salute")),
            (24, Some("Ferito")),
            (13, Some("Ferito")),
            (12, Some("Morente")),
            (0, None),
        ] {
            assert_eq!(
                health(&json!({"hp":hp,"maxHp":36,"visibility":{"health":true}})),
                h
            );
        }
    }
}
