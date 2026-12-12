use super::*;
use crate::platform::game::transformation::{CastingForm, casting_form};
use grimoria_compendium::magic::{CastPolicy, Edition, Formula, Ritual};

fn armor_allows_casting(training: &[(&str, Option<bool>)], edition: Edition) -> Option<bool> {
    let mut result = Some(true);
    for &(kind, proficient) in training {
        if kind == "shield" && edition == Edition::Revised {
            continue;
        }
        match proficient {
            Some(false) => return Some(false),
            None => result = None,
            Some(true) => {}
        }
    }
    result
}

/// Origins are evaluated independently. A selection made during a rest
/// overrides only the initial preparation of its own class.
fn spell_access(
    sheet: &LockedSheet,
    prepared_spells: &[rest_rules::PreparedSpells],
    source: &EntryRef,
    spell: &EntryRef,
) -> Access {
    let tracks = |key| {
        rest_rules::tracked_spells(&sheet.report, source, key)
            .is_some_and(|set| set.contains(spell))
    };
    let always = resources::rows(&sheet.report["alwaysPreparedSpells"]).any(|row| {
        resources::read_reference(&row["class"]).as_ref() == Some(source)
            && resources::read_reference(&row["entry"]).as_ref() == Some(spell)
    });
    let prepared = prepared_spells
        .iter()
        .find(|saved| &saved.class == source)
        .map_or_else(
            || tracks("spells-prepared"),
            |saved| saved.prepared.contains(spell),
        );
    let book = tracks("spellbook");
    let known = tracks("spells-known")
        || tracks("spell-cantrips")
        || selected_known(&sheet.report, source, spell);
    Access {
        known,
        prepared: always || prepared,
        book,
    }
}

fn selected_known(report: &Value, source: &EntryRef, spell: &EntryRef) -> bool {
    resources::rows(&report["choices"]).any(|choice| {
        // A tracked choice is historical after a replacement. Only its current
        // track can authorize the spell. Older untracked lists use this fallback.
        if !matches!(choice["spellPurpose"].as_str(), Some("cantrips" | "known"))
            || choice["selectionTrack"].is_string()
            || resources::read_reference(&choice["source"]).as_ref() != Some(source)
        {
            return false;
        }
        let Some(id) = choice["id"].as_str() else {
            return false;
        };
        resources::rows(&choice["options"]).any(|option| {
            resources::read_reference(&option["entry"]).as_ref() == Some(spell)
                && resources::rows(&report["retainedChoices"][id])
                    .any(|selected| selected == &option["id"])
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn historical_choice_is_only_a_fallback_for_untracked_known_spells() {
        let reference = |entry_id: &str| EntryRef {
            entry_id: entry_id.to_owned(),
            pack_id: "demo".to_owned(),
            pack_version: "1.0.0".to_owned(),
            revision: 1,
        };
        let source = reference("subclass.demo.indexer");
        let spell = reference("spell.demo.lantern");
        let mut report = json!({
            "choices": [{
                "id": "early-spells",
                "spellPurpose": "known",
                "source": source,
                "selectionTrack": format!("{}/spells-known", source.key()),
                "options": [{"id": "lantern", "entry": spell}]
            }],
            "retainedChoices": {"early-spells": ["lantern"]}
        });
        assert!(!selected_known(&report, &source, &spell));
        report["choices"][0]
            .as_object_mut()
            .unwrap()
            .remove("selectionTrack");
        assert!(selected_known(&report, &source, &spell));
    }
}

struct Access {
    known: bool,
    prepared: bool,
    book: bool,
}

#[derive(sqlx::FromRow)]
struct CasterRow {
    release_id: Uuid,
    entry_id: String,
    policy: Value,
}

fn casting_sources<'a>(sheet: &LockedSheet, pins: &'a [SheetReference]) -> Vec<&'a SheetReference> {
    let classes: BTreeSet<_> = resources::rows(&sheet.build["classes"])
        .filter_map(resources::read_reference)
        .collect();
    pins.iter()
        .filter(|pin| {
            pin.casting_ability.is_some()
                && (classes.contains(&resources::entry_reference(pin))
                    || pin.kind == "subclass" && resources::acquired(pin, &sheet.report).is_some())
        })
        .collect()
}

async fn casting_policies(tx: &mut Tx<'_>, sources: &[&SheetReference]) -> Result<Vec<CasterRow>> {
    Ok(sqlx::query_as("SELECT e.release_id,e.entry_id,e.entry #> '{data,spellcasting,castPolicy}' AS policy
        FROM unnest($1::uuid[],$2::text[]) p(release_id,entry_id) JOIN grimoria.catalog_entry_details e USING(release_id,entry_id)
        WHERE e.entry #> '{data,spellcasting,castPolicy}' IS NOT NULL")
        .bind(sources.iter().map(|p|p.release_id).collect::<Vec<_>>())
        .bind(sources.iter().map(|p|p.entry_id.as_str()).collect::<Vec<_>>()).fetch_all(&mut **tx).await?)
}

#[derive(Default)]
pub(super) struct NonItemCasting {
    pub(super) qualified: bool,
    pub(super) abilities: BTreeSet<String>,
}

impl NonItemCasting {
    fn add(&mut self, ability: Option<&str>) {
        self.qualified = true;
        if let Some(ability @ ("str" | "dex" | "con" | "int" | "wis" | "cha")) = ability {
            self.abilities.insert(ability.to_owned());
        }
    }
}

pub(super) async fn nonitem_casting(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &LockedSheet,
    pins: &[SheetReference],
    pools: &[resources::Pool],
) -> Result<NonItemCasting> {
    let mut result = NonItemCasting::default();
    let attuned_books = if rest_rules::study_sources(sheet).is_empty() {
        BTreeSet::new()
    } else {
        let inventory = equipment::sheet_items(tx, campaign, sheet.character_id).await?;
        equipment::spellbooks::attuned_sources(tx, campaign, actor, sheet, inventory.owned())
            .await?
    };
    let prepared = rest_rules::prepared_spells(sheet, pins, &attuned_books);
    let sources = casting_sources(sheet, pins);
    for row in casting_policies(tx, &sources).await? {
        let Some(pin) = sources
            .iter()
            .find(|pin| pin.release_id == row.release_id && pin.entry_id == row.entry_id)
        else {
            continue;
        };
        let source = resources::entry_reference(pin);
        let Ok(policy) = serde_json::from_value::<CastPolicy>(row.policy) else {
            continue;
        };
        for spell in pins.iter().filter(|pin| pin.kind == "spell") {
            let access = spell_access(
                sheet,
                &prepared,
                &source,
                &resources::entry_reference(spell),
            );
            if (access.known || access.prepared)
                && spell.spell_level.is_some_and(|level| {
                    level == 0
                        || pools.iter().any(|pool| {
                            matches!(pool.kind.as_str(), "spellSlot" | "pactSlot")
                                && pool.maximum > 0
                                && pool.slot_level.is_some_and(|rank| i32::from(rank) >= level)
                        })
                })
            {
                result.add(pin.casting_ability.as_deref());
                break;
            }
            let ritual_access = match policy.ritual {
                Ritual::None => false,
                Ritual::Book => access.book,
                Ritual::Known => access.known,
                Ritual::Prepared => access.prepared,
            };
            if ritual_access && sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT FROM grimoria.catalog_entries WHERE (release_id,entry_id,revision)=($1,$2,$3)
                 AND entry #> '{data,ritual}'='true'::jsonb)",
            ).bind(spell.release_id).bind(&spell.entry_id).bind(spell.revision).fetch_one(&mut **tx).await? {
                result.add(pin.casting_ability.as_deref());
                break;
            }
        }
    }
    // The acquired-only path has no objects, so the object attunement check is never reached.
    let grants = Box::pin(alternatives::available(
        tx,
        campaign,
        actor,
        sheet,
        pins,
        &equipment::SheetItems::default(),
        pools,
    ))
    .await?;
    for grant in grants {
        if u8::try_from(grant.base_level).is_ok_and(|base| !grant.modes(base, pools).is_empty()) {
            result.add(grant.casting_ability());
        }
    }
    Ok(result)
}

pub(in super::super) async fn has_nonitem_spell(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &LockedSheet,
    pins: &[SheetReference],
) -> Result<bool> {
    let pools = resources::visible_pools(&sheet.state, &sheet.report, pins);
    Ok(nonitem_casting(tx, campaign, actor, sheet, pins, &pools)
        .await?
        .qualified)
}

pub(super) struct Options {
    pub form: CastingForm,
    pub rows: Vec<OptionView>,
    pub targets: Vec<Value>,
    pub tracked_targets: Vec<crate::platform::combat::TrackedCastingTarget>,
    pub summon_variants: Option<Vec<Value>>,
    pub metamagic: Vec<alternatives::Meta>,
    pub materials: Vec<Value>,
    pub materials_required: bool,
    pub material_part_items: Vec<Vec<Value>>,
    pub spell_release: Uuid,
    pub data: Value,
    pub character_level: u8,
}

pub(super) async fn options(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &LockedSheet,
    spell: &EntryRef,
    combat: Option<&AbilityCombat>,
) -> Result<Options> {
    let pins = sheet_references(
        tx,
        campaign,
        actor.account_id,
        actor.is_dm,
        sheet.character_id,
    )
    .await?;
    let inventory = equipment::sheet_items(tx, campaign, sheet.character_id).await?;
    let attuned_books =
        equipment::spellbooks::attuned_sources(tx, campaign, actor, sheet, inventory.owned())
            .await?;
    let prepared = rest_rules::prepared_spells(sheet, &pins, &attuned_books);
    let pools = resources::visible_pools(&sheet.state, &sheet.report, &pins);
    let alternative =
        alternatives::available(tx, campaign, actor, sheet, &pins, &inventory, &pools).await?;
    let (release, name) = if let Some(pin) = pins
        .iter()
        .find(|pin| pin.kind == "spell" && same_reference(pin, spell))
    {
        (pin.release_id, pin.name.clone())
    } else if let Some(known) = alternative.iter().find(|a| &a.spell == spell) {
        (known.release, known.spell_name.clone())
    } else {
        return Err(Problem::missing());
    };
    let data: Value = sqlx::query_scalar("SELECT entry->'data' FROM grimoria.catalog_entry_details WHERE release_id=$1 AND entry_id=$2 AND revision=$3")
        .bind(release).bind(&spell.entry_id).bind(spell.revision).fetch_one(&mut **tx).await?;
    let summon = data
        .get("summon")
        .map(|value| {
            serde_json::from_value::<grimoria_compendium::summons::Definition>(value.clone())
                .map_err(|_| Problem::internal())
        })
        .transpose()?;
    let summon_variants = if let Some(profile) =
        summon.filter(|profile| !profile.variants.is_empty())
    {
        let authorized =
            crate::platform::combat::available_variant_ids(tx, campaign, release, &profile).await?;
        Some(
            profile
                .variants
                .into_iter()
                .filter(|row| authorized.contains(&row.id))
                .map(|row| json!({"id":row.id,"name":row.name}))
                .collect(),
        )
    } else {
        None
    };
    let level = data["level"]
        .as_u64()
        .and_then(|n| u8::try_from(n).ok())
        .ok_or_else(Problem::missing)?;
    let sources = casting_sources(sheet, &pins);
    let policies = casting_policies(tx, &sources).await?;
    let (active, gear) = equipment::combat_items(
        tx,
        campaign,
        actor,
        sheet.character_id,
        &sheet.state,
        &sheet.build,
        &pins,
        &inventory,
    )
    .await?;
    let mut stats = crate::platform::builder::storage::statistics_with_gear(
        &sheet.mode,
        &sheet.build,
        &sheet.state,
        Some(&sheet.report),
        &pins,
        active,
        &gear,
    )?;
    use grimoria_compendium::builder::{DerivedValue, ModifierOperation};
    stats
        .values
        .entry("roll.attack".to_string())
        .or_insert_with(|| DerivedValue {
            base: 0.,
            value: 0.,
            unit: None,
            contributions: Vec::new(),
            override_value: None,
        });
    crate::platform::game::effects::apply_statistics(&mut stats, &sheet.state, &pins)?;
    let training: Vec<_> = gear
        .iter()
        .filter(|item| item.equipped)
        .filter_map(|item| {
            let kind = equipment::mechanics::kind(&item.definition)?;
            matches!(kind, "armor" | "shield").then(|| {
                (
                    kind,
                    equipment::mechanics::armor_training(
                        &item.definition,
                        &sheet.report,
                        &sheet.build,
                    ),
                )
            })
        })
        .collect();
    let value = |key: &str| {
        stats
            .values
            .get(key)
            .map(|row| row.value)
            .filter(|n| n.is_finite() && n.fract() == 0. && n.abs() < 10000.)
            .map(|n| n as i32)
    };
    let char_level = sheet.state["level"]
        .as_u64()
        .and_then(|n| u8::try_from(n).ok())
        .filter(|n| (1..=20).contains(n))
        .unwrap_or_else(|| {
            u8::try_from(resources::rows(&sheet.build["classes"]).count()).unwrap_or_default()
        });
    let formula: Option<Formula> = data
        .get("castFormula")
        .cloned()
        .map(serde_json::from_value)
        .transpose()
        .map_err(|_| Problem::conflict("La formula acquisita non è valida."))?;
    let damage_profile: Option<grimoria_compendium::magic::DamageProfile> = data
        .get("castDamageProfile")
        .cloned()
        .map(serde_json::from_value)
        .transpose()
        .map_err(|_| Problem::conflict("Il profilo dei danni acquisito non è valido."))?;
    let exceptions = components::acquired(tx, &pins, &sheet.report).await?;
    let form = casting_form(&sheet.state)?;
    let trained: BTreeSet<_> =
        rest_rules::rest_choice::permanent_training(&sheet.state, &sheet.report, &pins)
            .chain(rest_rules::rest_choice::temporary_training(
                &sheet.state,
                &sheet.report,
                &pins,
            ))
            .collect();
    let mut rows = Vec::new();
    for row in policies {
        let src = sources
            .iter()
            .find(|p| p.release_id == row.release_id && p.entry_id == row.entry_id)
            .ok_or_else(Problem::internal)?;
        let policy: CastPolicy = serde_json::from_value(row.policy)
            .map_err(|_| Problem::conflict("Le modalità della fonte non sono interpretabili."))?;
        let source = resources::entry_reference(src);
        let access = spell_access(sheet, &prepared, &source, spell);
        if !access.known && !access.book && !access.prepared {
            continue;
        }
        let modifier = src
            .casting_ability
            .as_ref()
            .and_then(|a| value(&format!("ability.{a}.modifier")));
        let bonus = modifier.zip(value("proficiency.bonus")).map(|(a, b)| a + b);
        let mut required_focus = policy.required_focus;
        if let Some(required) = &mut required_focus
            && required.alternative_feature.is_some()
        {
            let allowed:Option<(Uuid,String)>=sqlx::query_as("SELECT target_release_id,target_entry_id FROM grimoria.catalog_relations WHERE release_id=$1 AND entry_id=$2 AND kind='/spellcasting/castPolicy/requiredFocus/alternativeFeature/target'")
                .bind(src.release_id).bind(&src.entry_id).fetch_optional(&mut **tx).await?;
            if !allowed.is_some_and(|(id, entry)| {
                pins.iter().any(|p| {
                    p.release_id == id
                        && p.entry_id == entry
                        && resources::acquired(p, &sheet.report).is_some()
                })
            }) {
                required.alternative = None;
            }
        }
        let focuses =
            components::focuses(&gear, &policy.focus_tags, required_focus.as_ref(), &trained);
        let mut add = |mode: Mode, rank: u8, pool: Option<&Pool>| {
            let (duration, concentration) = grimoria_compendium::magic::duration_at(&data, rank);
            let option = OptionView {
                spell: spell.clone(),
                spell_name: name.clone(),
                source: source.clone(),
                source_name: src.name.clone(),
                mode,
                level: rank,
                edition: policy.edition,
                resource_id: pool.map(|p| p.id),
                item_id: None,
                grant_choice_id: None,
                casting_time_variant: None,
                consume_item: false,
                cost: u32::from(pool.is_some()),
                remaining: pool.map(|p| p.current),
                available: pool.is_none_or(|p| p.current > 0),
                additional_costs: Vec::new(),
                meta_profile: Default::default(),
                effective_level: rank,
                applies_effect: false,
                armor_training: Some(true),
                additional_casting_minutes: 0,
                requires_casting_time_attestation: false,
                attack_mode: "normal",
                attack_bonus_dice: vec![],
                ability: src.casting_ability.clone(),
                save_dc: bonus.map(|b| 8 + b),
                saving_throw: None,
                attack_bonus: bonus,
                formula: formula
                    .as_ref()
                    .and_then(|f| f.resolve(rank, char_level, modifier)),
                damage_profile: Vec::new(),
                damage_upcast: None,
                casting_time: data["castingTime"].clone(),
                components: data["components"].clone(),
                range: data["range"].clone(),
                duration: duration.clone(),
                concentration,
                focuses: focuses.clone(),
                required_focus: required_focus.clone(),
                component_exceptions: Vec::new(),
                target_limit: None,
                requires_no_casting_ability_attestation: false,
                target_scope: None,
                target_usage: None,
                compatible_metamagic: Vec::new(),
            };
            rows.extend(option.with_casting_times(&data["castingAlternatives"]));
        };
        if access.known || access.prepared {
            if level == 0 {
                add(Mode::Cantrip, 0, None);
            } else {
                for pool in &pools {
                    let Some(rank) = pool.slot_level.filter(|rank| *rank >= level && *rank <= 9)
                    else {
                        continue;
                    };
                    match pool.kind.as_str() {
                        "spellSlot" => add(Mode::Slot, rank, Some(pool)),
                        "pactSlot" => add(Mode::Pact, rank, Some(pool)),
                        _ => (),
                    }
                }
            }
        }
        let ritual_allowed = match policy.ritual {
            Ritual::None => false,
            Ritual::Book => access.book,
            Ritual::Known => access.known,
            Ritual::Prepared => access.prepared,
        };
        if actor.is_dm {
            add(Mode::DmException, level, None);
        }
        if data["ritual"] == true && ritual_allowed {
            add(Mode::Ritual, level, None);
        }
    }
    let selected: Vec<_> = alternative
        .into_iter()
        .filter(|a| &a.spell == spell)
        .collect();
    let abilities = if selected
        .iter()
        .any(alternatives::Alternative::uses_wielder_ability)
    {
        nonitem_casting(tx, campaign, actor, sheet, &pins, &pools)
            .await?
            .abilities
    } else {
        BTreeSet::new()
    };
    let mut origins = Vec::new();
    for origin in selected {
        if origin.uses_wielder_ability() && !abilities.is_empty() {
            origins.extend(
                abilities
                    .iter()
                    .map(|ability| origin.with_wielder_ability(sheet.character_id, ability)),
            );
        } else {
            origins.push(origin);
        }
    }
    for origin in origins {
        let mut granted =
            origin.options(level, &pools, &stats, &data, formula.as_ref(), char_level)?;
        if origin.uses_wielder_ability() && abilities.is_empty() && sheet.mode == "transcription" {
            for mode in &mut granted {
                mode.requires_no_casting_ability_attestation = true;
            }
        }
        if origin.item_id().is_none() {
            let implements = components::focuses(&gear, &origin.focus_tags(), None, &trained);
            for mode in &mut granted {
                mode.focuses = implements.clone();
            }
        }
        rows.extend(granted);
    }
    let metamagic = alternatives::metamagic(tx, sheet, &pins, &pools).await?;
    let attack = &stats.values["roll.attack"];
    let has = |operation| {
        attack
            .contributions
            .iter()
            .any(|c| c.applied && c.operation == operation)
    };
    let dice = crate::platform::game::effects::bonus_dice(
        &sheet.state,
        crate::platform::game::effects::CheckScope::Attack,
    )?;
    let saving_throw = saving_throw::declaration(&data);
    for option in &mut rows {
        option.saving_throw = saving_throw;
        option.damage_profile = damage_profile
            .as_ref()
            .and_then(|profile| profile.resolve(option.level))
            .unwrap_or_default();
        option.damage_upcast = damage_profile
            .as_ref()
            .and_then(|profile| profile.upcast(option.level, level));
        option.armor_training =
            armor_allows_casting(&training, core_edition(&sheet.report, option.edition));
        option.additional_casting_minutes = if option.mode == Mode::Ritual { 10 } else { 0 };
        option.requires_casting_time_attestation = option.mode == Mode::Ritual
            || matches!(
                option.casting_time["unit"].as_str(),
                Some("round" | "minute" | "hour" | "day" | "special")
            )
            || option.casting_time["amount"]
                .as_u64()
                .is_some_and(|n| n > 1);

        if option.required_focus.is_some() && option.components.get("material").is_none() {
            option.components["material"] =
                json!({"description":"Strumento richiesto dalla fonte di lancio."});
        }
        option.component_exceptions = exceptions
            .iter()
            .filter(|rule| rule.applicable(&option.source, &form))
            .map(|rule| rule.kind.clone())
            .collect();
        option.meta_profile = grimoria_compendium::magic::SpellTraits::read(
            &data,
            option.level,
            char_level,
            value("ability.cha.modifier"),
        );
        option.applies_effect =
            crate::platform::game::effects::cast_source_operational(spell, &data)
                || super::consequences::restores_reduction(&data);
        option.attack_bonus = option
            .attack_bonus
            .map(|base| base.saturating_add(attack.value as i32));
        option.attack_mode = match (
            has(ModifierOperation::Advantage),
            has(ModifierOperation::Disadvantage),
        ) {
            (true, false) => "advantage",
            (false, true) => "disadvantage",
            _ => "normal",
        };
        option.attack_bonus_dice = dice.clone();
        if let Some(limit) = data.get("castTargetLimit") {
            let at = if limit["scale"] == "characterLevel" {
                char_level
            } else {
                option.level
            };
            let maximum = resources::rows(&limit["steps"])
                .filter(|s| s["at"].as_u64().is_some_and(|n| n <= u64::from(at)))
                .last()
                .and_then(|s| s["maximum"].as_u64())
                .ok_or_else(|| Problem::conflict("Il limite dei bersagli non è determinabile."))?;
            option.target_limit = Some(json!({"kind":limit["kind"],"maximum":maximum}));
        }
        option.compatible_metamagic = metamagic
            .iter()
            .filter(|meta| super::metamagic::compatible(meta, option))
            .map(|meta| meta.reference.clone())
            .collect();
    }
    let mut targets: Vec<_> = recipients(tx, campaign, actor, sheet.account_id)
        .await?
        .into_iter()
        .map(|person| json!({"kind":"person","id":person.id,"name":person.name}))
        .collect();
    if let Some(window) = combat {
        targets.extend(window.casting_targets(actor, sheet.character_id));
    }
    if super::identification::enabled(&data) {
        targets.extend(
            crate::platform::game::inventory::identification::targets(
                tx,
                campaign,
                actor,
                sheet.character_id,
            )
            .await?,
        );
    } else if combat.is_some() && data.get("objectToCreature").is_some() {
        targets.extend(
            crate::platform::game::inventory::object_form::targets(
                tx,
                campaign,
                actor,
                sheet.character_id,
            )
            .await?,
        );
    }
    let tracked_targets =
        if combat.is_none() && actor.is_dm && rows.iter().any(|row| row.target_usage.is_some()) {
            crate::platform::combat::tracked_casting_targets(tx, campaign).await?
        } else {
            Vec::new()
        };
    targets.extend(tracked_targets.iter().map(|row| row.projection()));
    let material = &data["components"]["material"];
    let materials_required = material.get("item").is_some();
    let mut parts = materials::InventoryMaterials {
        tx,
        campaign,
        actor,
        inventory: &inventory,
        release,
        spell_id: &spell.entry_id,
    };
    let materials = parts.candidates(material, "/components/material").await?;
    let mut material_part_items = Vec::new();
    if let Some(definitions) = material["parts"].as_array() {
        for (index, definition) in definitions.iter().enumerate() {
            material_part_items.push(
                parts
                    .candidates(definition, &format!("/components/material/parts/{index}"))
                    .await?,
            );
        }
    }
    Ok(Options {
        form,
        rows,
        targets,
        tracked_targets,
        summon_variants,
        materials,
        metamagic,
        materials_required,
        material_part_items,
        spell_release: release,
        character_level: char_level,
        data,
    })
}

#[cfg(test)]
mod armor_tests {
    use super::*;
    #[test]
    fn shield_training_and_unobserved_armor_follow_the_selected_rules() {
        let shield = [("shield", Some(false))];
        assert_eq!(armor_allows_casting(&shield, Edition::Classic), Some(false));
        assert_eq!(armor_allows_casting(&shield, Edition::Revised), Some(true));
        for edition in [Edition::Classic, Edition::Revised] {
            assert_eq!(armor_allows_casting(&[], edition), Some(true));
            assert_eq!(armor_allows_casting(&[("armor", None)], edition), None);
            assert_eq!(
                armor_allows_casting(&[("armor", None), ("armor", Some(false))], edition),
                Some(false)
            );
        }
    }
}
