use super::*;
use crate::platform::game::inventory::Field;
use grimoria_compendium::{
    builder::RuntimeStatistics,
    magic::{Alteration, Edition, Formula, GrantScaling},
};

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Meta {
    pub reference: EntryRef,
    pub name: String,
    pub kind: Alteration,
    pub edition: Edition,
    pub resource_id: Uuid,
    pub points: u32,
    pub current: u64,
    pub balances: Vec<(Uuid, u64)>,
}

pub(super) async fn metamagic(
    tx: &mut Tx<'_>,
    sheet: &LockedSheet,
    pins: &[SheetReference],
    pools: &[Pool],
) -> Result<Vec<Meta>> {
    let acquired: Vec<_> = pins
        .iter()
        .filter(|pin| {
            matches!(pin.kind.as_str(), "feature" | "option")
                && resources::acquired(pin, &sheet.report).is_some()
        })
        .collect();
    let resources: Vec<_> = pins.iter().filter(|p| p.kind == "resource").collect();
    let dedicated:Vec<(Uuid,String)>=sqlx::query_as("SELECT e.release_id,e.entry_id FROM unnest($1::uuid[],$2::text[]) p(release_id,entry_id)
        JOIN grimoria.catalog_entry_details e USING(release_id,entry_id) WHERE e.entry #>> '{data,spendPurpose}'='metamagic' ORDER BY e.release_id,e.entry_id")
        .bind(resources.iter().map(|p|p.release_id).collect::<Vec<_>>()).bind(resources.iter().map(|p|&p.entry_id).collect::<Vec<_>>()).fetch_all(&mut **tx).await?;
    let rows: Vec<(Uuid,String,Value,Uuid,String)>=sqlx::query_as("SELECT e.release_id,e.entry_id,e.entry #> '{data,metamagic}',r.target_release_id,r.target_entry_id
        FROM unnest($1::uuid[],$2::text[]) p(release_id,entry_id) JOIN grimoria.catalog_entry_details e USING(release_id,entry_id)
        JOIN grimoria.catalog_relations r ON (r.release_id,r.entry_id)=(e.release_id,e.entry_id)
        WHERE r.kind='/metamagic/resource/target' ORDER BY e.release_id,e.entry_id")
        .bind(acquired.iter().map(|p|p.release_id).collect::<Vec<_>>()).bind(acquired.iter().map(|p|p.entry_id.as_str()).collect::<Vec<_>>())
        .fetch_all(&mut **tx).await?;
    let mut result = Vec::new();
    for (release, entry, definition, cost_release, cost_entry) in rows {
        let src = acquired
            .iter()
            .find(|p| p.release_id == release && p.entry_id == entry)
            .ok_or_else(Problem::internal)?;
        let mut balances = Vec::new();
        // Spend restricted feat points before points that also serve other abilities.
        for pool in dedicated
            .iter()
            .filter_map(|(id, entry)| find_resource(pins, pools, *id, entry))
            .chain(find_resource(pins, pools, cost_release, &cost_entry))
        {
            if !balances.iter().any(|(id, _)| *id == pool.id) {
                balances.push((pool.id, pool.current));
            }
        }
        let Some(&(resource_id, _)) = balances.first() else {
            continue;
        };
        let kind =
            serde_json::from_value(definition["kind"].clone()).map_err(|_| Problem::internal())?;
        let edition = serde_json::from_value(definition["edition"].clone())
            .map_err(|_| Problem::internal())?;
        let points = definition["points"]
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .ok_or_else(Problem::internal)?;
        result.push(Meta {
            reference: resources::entry_reference(src),
            name: src.name.clone(),
            kind,
            edition,
            resource_id,
            points,
            current: balances.iter().map(|(_, n)| *n).sum(),
            balances,
        });
    }
    Ok(result)
}
fn find_resource<'a>(
    pins: &[SheetReference],
    pools: &'a [Pool],
    release: Uuid,
    entry: &str,
) -> Option<&'a Pool> {
    let source = pins
        .iter()
        .find(|p| p.release_id == release && p.entry_id == entry)?;
    pools.iter().find(|p| p.derives_from(source))
}

#[derive(sqlx::FromRow)]
struct Edge {
    release_id: Uuid,
    entry_id: String,
    target_release_id: Uuid,
    target_entry_id: String,
    definition: Value,
    target_group: Option<String>,
    pack_id: String,
    version: String,
    revision: i32,
    spell_name: String,
    base_level: i32,
    ritual: bool,
    cost_release: Option<Uuid>,
    cost_entry: Option<String>,
    class_release: Option<Uuid>,
    class_entry: Option<String>,
}

#[derive(Clone)]
pub(super) struct Alternative {
    pub source: EntryRef,
    pub name: String,
    pub spell: EntryRef,
    pub release: Uuid,
    pub spell_name: String,
    pub base_level: i32,
    prepared_ritual: bool,
    detail: Value,
    item: Option<Uuid>,
    grant_choice: Option<Uuid>,
    pool: Option<(Uuid, u64)>,
    uses_item: bool,
    point_cost: u32,
    rank_cost_limit: Option<(u32, u32)>,
    pact_class: Option<EntryRef>,
    target_usage: Option<target_usage::Rule>,
}

fn grant_choice_id(character: Uuid, group: &str) -> Uuid {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    hash.update(b"grimoria.magic.grant-choice.v1");
    hash.update(character.as_bytes());
    hash.update(group.as_bytes());
    let mut bytes = [0; 16];
    bytes.copy_from_slice(&hash.finalize()[..16]);
    Uuid::from_bytes(bytes)
}

/// Scope keys include the ancestor choices for this acquisition and remain private.
fn selected_spells(report: &Value, sources: &[&SheetReference]) -> Vec<Value> {
    let by_ref: BTreeMap<_, _> = sources
        .iter()
        .map(|pin| (resources::entry_reference(pin), pin.release_id))
        .collect();
    let mut entries = Vec::new();
    for group in resources::rows(&report["choices"]) {
        let Some(id) = group["id"].as_str() else {
            continue;
        };
        let Some((_, local)) = id.rsplit_once('/') else {
            continue;
        };
        let Some(source) = resources::read_reference(&group["source"]) else {
            continue;
        };
        let Some(release) = by_ref.get(&source) else {
            continue;
        };
        let Some(picks) = report["retainedChoices"][id].as_array() else {
            continue;
        };
        for option in resources::rows(&group["options"]).filter(|o| picks.contains(&o["id"])) {
            if let Some(spell) = resources::read_reference(&option["entry"])
                && spell.entry_id.starts_with("spell.")
            {
                entries.push(json!({"release_id":release,"entry_id":source.entry_id,"group_key":id,"local_id":local,
                    "pack_id":spell.pack_id,"version":spell.pack_version,"target":spell.entry_id,"revision":spell.revision}));
            }
        }
    }
    entries
}

fn selected_abilities(
    report: &Value,
    character: Uuid,
    source: &EntryRef,
    local_id: &str,
    target_group: Option<&str>,
) -> Vec<(Uuid, String)> {
    let mut results = Vec::new();
    for group in resources::rows(&report["choices"]) {
        let Some(id) = group["id"].as_str() else {
            continue;
        };
        if target_group.is_some_and(|other| {
            other.rsplit_once('/').map(|(scope, _)| scope)
                != id.rsplit_once('/').map(|(scope, _)| scope)
        }) || id.rsplit('/').next() != Some(local_id)
            || resources::read_reference(&group["source"]).as_ref() != Some(source)
        {
            continue;
        }
        let Some([selected]) = report["retainedChoices"][id].as_array().map(Vec::as_slice) else {
            continue;
        };
        let Ok(ability) =
            serde_json::from_value::<grimoria_compendium::builder::Ability>(selected.clone())
        else {
            continue;
        };
        if !resources::rows(&group["options"]).any(|option| option["id"] == *selected) {
            continue;
        }
        let key = match target_group {
            Some(target) => grant_choice_id(character, &format!("{id}\0{target}")),
            None => grant_choice_id(character, id),
        };
        results.push((key, ability.key().to_owned()));
    }
    results
}

/// Resolve the exact edge published by the granting release, including cross-pack
/// dependencies. Merely knowing the target reference never grants a cast.
pub(super) async fn available(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &LockedSheet,
    pins: &[SheetReference],
    inventory: &equipment::SheetItems,
    pools: &[Pool],
) -> Result<Vec<Alternative>> {
    let acquired: Vec<_> = pins
        .iter()
        .filter(|p| {
            matches!(
                p.kind.as_str(),
                "feat" | "feature" | "option" | "trait" | "species" | "lineage" | "background"
            ) && (resources::acquired(p, &sheet.report).is_some()
                || ["species", "background", "lineage"].iter().any(|key| {
                    resources::read_reference(&sheet.build[key]).as_ref()
                        == Some(&resources::entry_reference(p))
                }))
        })
        .collect();
    let mut releases = acquired.iter().map(|p| p.release_id).collect::<Vec<_>>();
    let mut entries = acquired
        .iter()
        .map(|p| p.entry_id.clone())
        .collect::<Vec<_>>();
    let mut objects = Vec::new();
    for item in inventory.owned() {
        if crate::platform::game::effects::suppression::item_suppressed(
            &sheet.state,
            item.id,
            &item.definition,
        )? {
            continue;
        }
        let Some(id) = item
            .definition
            .pointer("/mechanics/releaseId")
            .and_then(Value::as_str)
            .and_then(|s| Uuid::parse_str(s).ok())
        else {
            continue;
        };
        if item
            .definition
            .pointer("/mechanics/data/itemCasting")
            .is_none()
        {
            continue;
        }
        let Some(r) = resources::read_reference(&item.definition["reference"]) else {
            continue;
        };
        if !inventory::definition_visible(tx, campaign, actor, item).await?
            || !inventory::has_property_access(tx, campaign, actor, item, Field::Mechanics).await?
            || !inventory::has_property_access(tx, campaign, actor, item, Field::Reference).await?
        {
            continue;
        }
        if equipment::attunement::gate(item).is_some()
            && (item.runtime["attuned"] != true
                || !equipment::attunement::permits(tx, campaign, actor, sheet, pins, item).await?)
        {
            continue;
        }
        if sentient::requires_control(item)
            && !sentient::wielder_controls_item(item, sheet.character_id)
        {
            continue;
        }
        let view = inventory::view_item(tx, campaign, actor, item).await?;
        releases.push(id);
        entries.push(r.entry_id.clone());
        objects.push((
            id,
            r,
            item,
            view["name"].as_str().unwrap_or("Oggetto").to_owned(),
        ));
    }
    if releases.is_empty() {
        return Ok(Vec::new());
    }
    let edges: Vec<Edge> = sqlx::query_as(include_str!("alternatives.sql"))
        .bind(releases)
        .bind(entries)
        .bind(campaign)
        .bind(actor.account_id)
        .bind(actor.is_dm)
        .bind(json!(selected_spells(&sheet.report, &acquired)))
        .fetch_all(&mut **tx)
        .await?;
    let charges = equipment::pools_from(tx, campaign, actor, inventory.owned()).await?;
    let character_level = sheet.state["level"]
        .as_u64()
        .filter(|n| (1..=20).contains(n))
        .unwrap_or_else(|| resources::rows(&sheet.build["classes"]).count() as u64);
    let mut class_levels = BTreeMap::<EntryRef, u8>::new();
    if edges.iter().any(|edge| edge.class_release.is_some()) {
        for class in resources::rows(&sheet.build["classes"]).filter_map(resources::read_reference)
        {
            let level = class_levels.entry(class).or_default();
            *level = level.saturating_add(1);
        }
    }
    let mut out = Vec::new();
    for edge in edges {
        let spell = EntryRef {
            entry_id: edge.target_entry_id,
            pack_id: edge.pack_id,
            pack_version: edge.version,
            revision: edge.revision,
        };
        if edge.definition.get("baseCharges").is_some() {
            for (id, r, item, name) in &objects {
                if *id != edge.release_id
                    || r.entry_id != edge.entry_id
                    || edge.definition["requiresEquipped"] == true
                        && item.runtime["equipped"] != true
                    || edge.definition["requiresAttuned"] == true && item.runtime["attuned"] != true
                {
                    continue;
                }
                let pool = charges
                    .iter()
                    .find(|p| p.charge_item == Some(item.id))
                    .map(|p| (p.id, p.current));
                if edge.definition["baseCharges"].as_u64().unwrap_or(1) > 0
                    && (pool.is_none() || !equipment::spend_presence_met(item))
                {
                    continue;
                }
                out.push(Alternative {
                    source: r.clone(),
                    name: name.clone(),
                    spell: spell.clone(),
                    release: edge.target_release_id,
                    base_level: edge.base_level,
                    prepared_ritual: false,
                    spell_name: edge.spell_name.clone(),
                    detail: edge.definition.clone(),
                    item: Some(item.id),
                    grant_choice: None,
                    pool,
                    uses_item: edge.definition["consumeItem"] == true,
                    point_cost: 0,
                    rank_cost_limit: None,
                    pact_class: None,
                    target_usage: None,
                });
            }
        } else if let Some(src) = acquired
            .iter()
            .find(|p| p.release_id == edge.release_id && p.entry_id == edge.entry_id)
        {
            let class = if edge.definition.get("class").is_some() {
                let expected_entry = edge
                    .definition
                    .pointer("/class/target")
                    .and_then(Value::as_str);
                let Some(class) = pins.iter().find(|pin| {
                    pin.kind == "class"
                        && Some(pin.release_id) == edge.class_release
                        && Some(pin.entry_id.as_str()) == edge.class_entry.as_deref()
                        && expected_entry == Some(pin.entry_id.as_str())
                }) else {
                    continue;
                };
                Some(resources::entry_reference(class))
            } else {
                None
            };
            let class_level = class.as_ref().and_then(|r| class_levels.get(r)).copied();
            if class.is_some() && class_level.is_none_or(|n| n > 20) {
                continue;
            }
            let required_level = edge.definition["minLevel"].as_u64().unwrap_or(u64::MAX);
            if class_level.map_or(character_level, u64::from) < required_level {
                continue;
            }
            let pool = edge
                .cost_release
                .zip(edge.cost_entry)
                .and_then(|(id, entry)| find_resource(pins, pools, id, &entry))
                .map(|p| (p.id, p.current));
            let point_cost = match edge.definition.pointer("/resource/amount") {
                None => u32::from(pool.is_some()),
                Some(amount) => match amount.as_u64().and_then(|n| u32::try_from(n).ok()) {
                    Some(n @ 1..) => n,
                    _ => continue,
                },
            };
            let pact_class = if edge.definition["slotPayment"] == "pact" {
                let (Some(class), Some((_, _))) = (class, pool) else {
                    continue;
                };
                Some(class)
            } else {
                None
            };
            let target_usage = edge
                .definition
                .get("targetUsage")
                .map(|rule| {
                    serde_json::from_value::<target_usage::Rule>(rule.clone())
                        .map_err(|_| Problem::internal())
                })
                .transpose()?;
            let rank_cost_limit = if let Some(declared) = edge.definition.get("scaling") {
                let (Some(level), Ok(scaling)) = (
                    class_level,
                    serde_json::from_value::<GrantScaling>(declared.clone()),
                ) else {
                    continue;
                };
                if !scaling.valid() || edge.definition.get("resource").is_none() {
                    continue;
                }
                scaling
                    .limits
                    .iter()
                    .rev()
                    .find(|step| step.class_level <= level)
                    .map(|step| (scaling.cost_per_level, step.maximum_cost))
            } else {
                None
            };
            let source = resources::entry_reference(src);
            let choices = if let Some(group) = edge.definition["abilityChoice"].as_str() {
                selected_abilities(
                    &sheet.report,
                    sheet.character_id,
                    &source,
                    group,
                    edge.target_group.as_deref(),
                )
                .into_iter()
                .map(|(key, ability)| (Some(key), Some(ability)))
                .collect()
            } else {
                vec![(
                    edge.target_group
                        .as_deref()
                        .map(|id| grant_choice_id(sheet.character_id, id)),
                    None,
                )]
            };
            for (grant_choice, ability) in choices {
                let mut detail = edge.definition.clone();
                if let Some(ability) = ability {
                    detail["ability"] = json!(ability);
                }
                out.push(Alternative {
                    source: source.clone(),
                    name: src.name.clone(),
                    spell: spell.clone(),
                    release: edge.target_release_id,
                    base_level: edge.base_level,
                    prepared_ritual: edge.ritual && edge.definition["alwaysPrepared"] == true,
                    spell_name: edge.spell_name.clone(),
                    detail,
                    item: None,
                    grant_choice,
                    pool,
                    uses_item: false,
                    point_cost,
                    rank_cost_limit,
                    pact_class: pact_class.clone(),
                    target_usage: target_usage.clone(),
                });
            }
        }
    }
    Ok(out)
}

impl Alternative {
    pub(super) fn casting_ability(&self) -> Option<&str> {
        self.detail["ability"].as_str()
    }

    pub(super) fn uses_wielder_ability(&self) -> bool {
        self.item.is_some() && self.detail["abilitySource"] == "wielder"
    }

    pub(super) fn with_wielder_ability(&self, character: Uuid, ability: &str) -> Self {
        let mut profile = self.clone();
        profile.detail["ability"] = json!(ability);
        profile.grant_choice = Some(grant_choice_id(
            character,
            &format!("item-wielder/{ability}"),
        ));
        profile
    }

    pub(super) fn focus_tags(&self) -> Vec<String> {
        self.detail["focusTags"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|s| s.as_str().map(str::to_owned))
            .collect()
    }
    pub(super) fn item_id(&self) -> Option<Uuid> {
        self.item
    }
    pub(super) fn modes(
        &self,
        base: u8,
        pools: &[Pool],
    ) -> Vec<(Mode, u8, Option<(Uuid, u64)>, u32)> {
        let number = |key: &str| self.detail[key].as_u64().and_then(|v| u8::try_from(v).ok());
        if self.item.is_some() {
            let lo = number("baseLevel").unwrap_or(base);
            let hi = number("maxLevel").unwrap_or(lo);
            if lo < base {
                return vec![];
            }
            return (lo..=hi)
                .map(|level| {
                    let charge = self.detail["baseCharges"].as_u64().unwrap_or(0)
                        + (level - lo) as u64
                            * self.detail["chargesPerLevel"].as_u64().unwrap_or(0);
                    (Mode::Item, level, self.pool, charge as u32)
                })
                .collect();
        }
        if let Some(class) = &self.pact_class {
            return pools
                .iter()
                .filter(|p| p.kind == "pactSlot" && p.has_source(class))
                .filter_map(|p| {
                    p.slot_level
                        .filter(|&level| level >= base && base > 0)
                        .map(|level| (Mode::Pact, level, Some((p.id, p.current)), 1))
                })
                .collect();
        }
        if self.detail["ritualOnly"] == true {
            return vec![(Mode::Ritual, base, None, 0)];
        }
        let mut out = Vec::new();
        if self.prepared_ritual {
            out.push((Mode::Ritual, base, None, 0));
        }
        if self.pool.is_some()
            || self.detail.get("resource").is_none()
                && (base == 0 || self.detail.get("freeLevel").is_some())
        {
            let start = number("freeLevel").unwrap_or(base);
            if start >= base {
                let (step, cap) = self.rank_cost_limit.unwrap_or((1, self.point_cost));
                let mode = if base == 0 {
                    Mode::Cantrip
                } else {
                    Mode::Resource
                };
                for rank in start..=9 {
                    let Some(cost) = u32::from(rank - start)
                        .checked_mul(step)
                        .and_then(|extra| self.point_cost.checked_add(extra))
                        .filter(|cost| *cost <= cap)
                    else {
                        break;
                    };
                    out.push((mode, rank, self.pool, cost));
                }
            }
        }
        if self.detail["castWithSlots"] == true && base > 0 {
            for p in pools {
                if let Some(level) = p.slot_level.filter(|n| *n >= base) {
                    let mode = match p.kind.as_str() {
                        "spellSlot" => Mode::Slot,
                        "pactSlot" => Mode::Pact,
                        _ => continue,
                    };
                    out.push((mode, level, Some((p.id, p.current)), 1));
                }
            }
        }
        out
    }

    pub(super) fn options(
        &self,
        base: u8,
        pools: &[Pool],
        stats: &RuntimeStatistics,
        data: &Value,
        formula: Option<&Formula>,
        char_level: u8,
    ) -> Result<Vec<OptionView>> {
        let ability = self.detail["ability"].as_str();
        let value = |key: &str| {
            stats
                .values
                .get(key)
                .map(|v| v.value)
                .filter(|n| n.is_finite() && n.fract() == 0.0 && n.abs() < 10000.0)
                .map(|n| n as i32)
        };
        let modifier = if ability.is_none() && self.uses_wielder_ability() {
            Some(0)
        } else {
            ability.and_then(|a| value(&format!("ability.{a}.modifier")))
        };
        let bonus = modifier.zip(value("proficiency.bonus")).map(|(a, b)| a + b);
        let edition = serde_json::from_value(self.detail["edition"].clone())
            .map_err(|_| Problem::internal())?;
        let additional_costs = self
            .pact_class
            .as_ref()
            .and(self.pool)
            .and_then(|(id, remaining)| {
                let pool = pools.iter().find(|p| p.id == id)?;
                Some(ResourceCost {
                    resource_id: id,
                    remaining,
                    name: pool.name().to_owned(),
                    cost: self.point_cost,
                })
            })
            .into_iter()
            .collect::<Vec<_>>();
        Ok(self
            .modes(base, pools)
            .into_iter()
            .flat_map(|(mode, level, pool, cost)| {
                let (duration, concentration) =
                    grimoria_compendium::magic::duration_at(data, level);
                let granted_benefits = !matches!(mode, Mode::Slot | Mode::Pact)
                    && !(mode == Mode::Ritual && self.prepared_ritual);
                let mut components = data["components"].clone();
                let component_mode = if self.item.is_some() {
                    &self.detail["components"]
                } else {
                    &self.detail["freeComponents"]
                };
                if granted_benefits && component_mode == "none" {
                    components = json!({});
                }
                if granted_benefits
                    && component_mode == "without-material"
                    && let Some(fields) = components.as_object_mut()
                {
                    fields.remove("material");
                }
                let fixed_time = self.detail.get("castingTime");
                let option = OptionView {
                    spell: self.spell.clone(),
                    spell_name: self.spell_name.clone(),
                    source: self.source.clone(),
                    source_name: self.name.clone(),
                    mode,
                    level,
                    edition,
                    resource_id: pool.map(|p| p.0),
                    item_id: self.item,
                    grant_choice_id: self.grant_choice,
                    casting_time_variant: None,
                    cost,
                    remaining: pool.map(|p| p.1),
                    available: pool.is_none_or(|p| p.1 >= u64::from(cost))
                        && additional_costs
                            .iter()
                            .all(|row| row.remaining >= u64::from(row.cost)),
                    additional_costs: additional_costs.clone(),
                    consume_item: self.uses_item,
                    meta_profile: Default::default(),
                    effective_level: level,
                    applies_effect: false,
                    armor_training: Some(true),
                    additional_casting_minutes: 0,
                    requires_casting_time_attestation: false,
                    attack_mode: "normal",
                    attack_bonus_dice: vec![],
                    ability: ability.map(str::to_owned),
                    save_dc: self.detail["fixedDc"]
                        .as_i64()
                        .map(|n| n as i32)
                        .or(bonus.map(|b| 8 + b)),
                    attack_bonus: self.detail["fixedAttack"]
                        .as_i64()
                        .map(|n| n as i32)
                        .or(bonus),
                    formula: formula.and_then(|f| f.resolve(level, char_level, modifier)),
                    saving_throw: None,
                    damage_profile: Vec::new(),
                    damage_upcast: None,
                    casting_time: fixed_time.unwrap_or(&data["castingTime"]).clone(),
                    range: data["range"].clone(),
                    duration: duration.clone(),
                    components,
                    concentration: concentration
                        && !(granted_benefits && self.detail["freeConcentration"] == "none"),
                    focuses: vec![],
                    required_focus: None,
                    component_exceptions: Vec::new(),
                    target_limit: None,
                    requires_no_casting_ability_attestation: false,
                    target_scope: (granted_benefits && self.detail["targetScope"] == "self")
                        .then_some("self"),
                    target_usage: self.target_usage.clone(),
                    compatible_metamagic: Vec::new(),
                };
                if fixed_time.is_some() {
                    // This origin supplies its own timing for the cast.
                    vec![option]
                } else {
                    option.with_casting_times(&data["castingAlternatives"])
                }
            })
            .collect())
    }
}
