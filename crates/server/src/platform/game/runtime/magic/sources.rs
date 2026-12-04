use super::*;
use grimoria_compendium::magic::{CastPolicy, Formula, Ritual};

/// Origins are evaluated independently. A selection made during a rest
/// overrides only the initial preparation of its own class.
fn spell_access(
    sheet: &LockedSheet,
    pins: &[SheetReference],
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
    let prepared = rest_rules::prepared_spells(sheet, pins)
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
        if !matches!(choice["spellPurpose"].as_str(), Some("cantrips" | "known"))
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

pub(super) struct Options {
    pub rows: Vec<OptionView>,
    pub targets: Vec<Value>,
    pub metamagic: Vec<alternatives::Meta>,
    pub materials: Vec<Value>,
    pub materials_required: Option<(Uuid, String)>,
    pub spell_release: Uuid,
    pub untrained_armor: bool,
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
    let level = data["level"]
        .as_u64()
        .and_then(|n| u8::try_from(n).ok())
        .ok_or_else(Problem::missing)?;
    let classes: BTreeSet<_> = resources::rows(&sheet.build["classes"])
        .filter_map(resources::read_reference)
        .collect();
    let sources: Vec<_> = pins
        .iter()
        .filter(|pin| {
            pin.casting_ability.is_some()
                && (classes.contains(&resources::entry_reference(pin))
                    || pin.kind == "subclass" && resources::acquired(pin, &sheet.report).is_some())
        })
        .collect();
    let policies: Vec<CasterRow> = sqlx::query_as("SELECT e.release_id,e.entry_id,e.entry #> '{data,spellcasting,castPolicy}' AS policy
        FROM unnest($1::uuid[],$2::text[]) p(release_id,entry_id) JOIN grimoria.catalog_entry_details e USING(release_id,entry_id)
        WHERE e.entry #> '{data,spellcasting,castPolicy}' IS NOT NULL")
        .bind(sources.iter().map(|p|p.release_id).collect::<Vec<_>>())
        .bind(sources.iter().map(|p|p.entry_id.as_str()).collect::<Vec<_>>()).fetch_all(&mut **tx).await?;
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
    );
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
    let untrained_armor = gear.iter().any(|item| {
        item.equipped
            && equipment::mechanics::armor_training(&item.definition, &sheet.report, &sheet.build)
                == Some(false)
    });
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
    let mut rows = Vec::new();
    for row in policies {
        let src = sources
            .iter()
            .find(|p| p.release_id == row.release_id && p.entry_id == row.entry_id)
            .ok_or_else(Problem::internal)?;
        let policy: CastPolicy = serde_json::from_value(row.policy)
            .map_err(|_| Problem::conflict("Le modalità della fonte non sono interpretabili."))?;
        let source = resources::entry_reference(src);
        let access = spell_access(sheet, &pins, &source, spell);
        if !access.known && !access.book && !access.prepared {
            continue;
        }
        let modifier = src
            .casting_ability
            .as_ref()
            .and_then(|a| value(&format!("ability.{a}.modifier")));
        let bonus = modifier.zip(value("proficiency.bonus")).map(|(a, b)| a + b);
        let focuses: Vec<_> = gear
            .iter()
            .filter(|i| {
                i.visible
                    && i.equipped
                    && policy
                        .focus_tags
                        .iter()
                        .map(String::as_str)
                        .chain(["grimoria:equipment/component-pouch"])
                        .any(|tag| {
                            grimoria_compendium::semantic::equipment_has_tag(
                                &i.definition["mechanics"],
                                tag,
                            )
                        })
            })
            .map(|i| json!({"id":i.id,"name":i.name}))
            .collect();
        let mut add = |mode: Mode, rank: u8, pool: Option<&Pool>| {
            let (duration, concentration) = grimoria_compendium::magic::duration_at(&data, rank);
            rows.push(OptionView {
                spell: spell.clone(),
                spell_name: name.clone(),
                source: source.clone(),
                source_name: src.name.clone(),
                mode,
                level: rank,
                edition: policy.edition,
                resource_id: pool.map(|p| p.id),
                item_id: None,
                consume_item: false,
                cost: u32::from(pool.is_some()),
                remaining: pool.map(|p| p.current),
                available: pool.is_none_or(|p| p.current > 0),
                meta_profile: Default::default(),
                effective_level: rank,
                applies_effect: false,
                attack_mode: "normal",
                attack_bonus_dice: vec![],
                ability: src.casting_ability.clone(),
                save_dc: bonus.map(|b| 8 + b),
                attack_bonus: bonus,
                formula: formula
                    .as_ref()
                    .and_then(|f| f.resolve(rank, char_level, modifier)),
                casting_time: data["castingTime"].clone(),
                components: data["components"].clone(),
                range: data["range"].clone(),
                duration: duration.clone(),
                concentration,
                focuses: focuses.clone(),
                target_limit: None,
                compatible_metamagic: Vec::new(),
            });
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
    for origin in alternative.iter().filter(|a| &a.spell == spell) {
        rows.extend(origin.options(level, &pools, &stats, &data, formula.as_ref(), char_level)?);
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
    for option in &mut rows {
        option.meta_profile = grimoria_compendium::magic::SpellTraits::read(
            &data,
            option.level,
            char_level,
            value("ability.cha.modifier"),
        );
        option.applies_effect =
            crate::platform::game::effects::cast_source_operational(spell, &data);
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
    let material: Option<(Uuid, String)> = if data.pointer("/components/material/item").is_some() {
        Some(sqlx::query_as("SELECT target_release_id,target_entry_id FROM grimoria.catalog_relations WHERE release_id=$1 AND entry_id=$2 AND kind='/components/material/item/target'")
            .bind(release).bind(&spell.entry_id).fetch_one(&mut **tx).await?)
    } else {
        None
    };
    let mut materials = Vec::new();
    if let Some((release, entry)) = &material {
        let wanted: EntryRef = {
            let (pack_id,pack_version,revision):(String,String,i32)=sqlx::query_as("SELECT pack_id,version,revision FROM grimoria.catalog_entry_details WHERE release_id=$1 AND entry_id=$2")
                .bind(release).bind(entry).fetch_one(&mut **tx).await?;
            EntryRef {
                pack_id,
                pack_version,
                revision,
                entry_id: entry.clone(),
            }
        };
        use crate::platform::game::inventory::{self, Field};
        for item in inventory.owned() {
            if resources::read_reference(&item.definition["reference"]).as_ref() != Some(&wanted)
                || !inventory::definition_visible(tx, campaign, actor, item).await?
                || !inventory::has_property_access(tx, campaign, actor, item, Field::Reference)
                    .await?
            {
                continue;
            }
            let view = inventory::view_item(tx, campaign, actor, item).await?;
            materials.push(json!({"id":item.id,"quantity":item.quantity,"name":view["name"]}));
        }
    }
    Ok(Options {
        rows,
        targets,
        materials,
        metamagic,
        materials_required: material,
        spell_release: release,
        untrained_armor,
        character_level: char_level,
        data,
    })
}
