//! An effect stores the validated definition selected at application. Clients cannot submit it.
use super::*;
use grimoria_compendium::{
    builder::{Ability, DerivedValue},
    rules::{Context, Definition, Operation, Stat, Trigger, Truth},
};

pub(super) struct Facts {
    modifiers: [Option<i32>; 6],
    incapacitated: Truth,
}

impl Facts {
    fn new(statistics: &RuntimeStatistics) -> Self {
        let modifiers = [
            Ability::Str,
            Ability::Dex,
            Ability::Con,
            Ability::Int,
            Ability::Wis,
            Ability::Cha,
        ]
        .map(|ability| {
            statistics
                .values
                .get(&format!("ability.{}.modifier", ability.key()))
                .and_then(|v| {
                    (v.value.fract() == 0.0 && (-5.0..=10.0).contains(&v.value))
                        .then_some(v.value as i32)
                })
        });
        Self {
            modifiers,
            incapacitated: Truth::Unknown,
        }
    }
}

impl Context for Facts {
    fn equipped_tag(&self, _: &str) -> Truth {
        Truth::Unknown
    }
    fn incapacitated(&self) -> Truth {
        self.incapacitated
    }
    fn ability_modifier(&self, ability: Ability) -> Option<i32> {
        self.modifiers[match ability {
            Ability::Str => 0,
            Ability::Dex => 1,
            Ability::Con => 2,
            Ability::Int => 3,
            Ability::Wis => 4,
            Ability::Cha => 5,
        }]
    }
}

#[derive(Eq, PartialEq, Ord, PartialOrd)]
pub(super) enum StackKey {
    Qualified(QualifiedRule),
    Entry(EntryRef),
    Composed { pack: String, entry: String },
}

impl Effect {
    pub(super) fn displayed_modifiers(&self) -> impl Iterator<Item = Modifier> + '_ {
        self.definition
            .as_ref()
            .filter(|_| self.rule() != Some(QualifiedRule::Haste))
            .into_iter()
            .flat_map(|def| &def.contributions)
            .filter_map(|row| {
                let amount = row.value.as_ref()?.constant_value()?;
                match (row.stat, row.operation) {
                    (Stat::ArmorClass, Operation::Minimum) => Some(Modifier::ArmorFloor { amount }),
                    (Stat::ArmorClass, _) => Some(Modifier::ArmorClass { amount }),
                    (Stat::Walk, _) => Some(Modifier::Walk { amount }),
                    (Stat::AllSpeeds, Operation::MultiplyPercent) => {
                        Some(Modifier::SpeedFactor { amount })
                    }
                    (Stat::AllSpeeds, _) => Some(Modifier::Speed { amount }),
                    _ => None,
                }
            })
    }

    pub(super) fn stack_key(&self) -> Option<StackKey> {
        if self.suppressed() {
            return None;
        }
        let qualified = self.rule().filter(|rule| rule.applies_mechanics());
        if qualified == Some(QualifiedRule::Haste) {
            return qualified.map(StackKey::Qualified);
        }
        if self.operational
            && let Some(reference) = &self.reference
        {
            let additional_action = self
                .lifecycle
                .as_ref()
                .is_some_and(|rule| rule.additional_action.is_some());
            let speed_factor = self.definition.as_ref().is_some_and(|rule| {
                rule.contributions
                    .iter()
                    .any(|row| row.operation == Operation::MultiplyPercent)
            });
            if additional_action || speed_factor {
                if additional_action
                    && speed_factor
                    && let Some(group) = qualified_bindings::continuity(reference)
                {
                    return Some(StackKey::Qualified(group));
                }
                return Some(StackKey::Composed {
                    pack: reference.pack_id.clone(),
                    entry: reference.entry_id.clone(),
                });
            }
        }
        if let Some(rule) = qualified {
            return Some(StackKey::Qualified(rule));
        }
        let reference = self.reference.as_ref()?;
        self.definition.as_ref()?;
        // The two migrated releases keep the same numeric contributions on the
        // four reviewed sources. The casting data added in 1.5.0 is separate.
        if matches!(
            (reference.pack_version.as_str(), reference.revision),
            ("1.4.0", 4) | ("1.5.0", 5)
        ) {
            for edition in ["2014", "2024"] {
                if reference.pack_id == format!("official.phb-{edition}") {
                    for (slug, group) in [
                        ("shield", QualifiedRule::Shield),
                        ("longstrider", QualifiedRule::Longstrider),
                    ] {
                        if reference.entry_id == format!("spell.phb-{edition}.n-1-{slug}") {
                            return Some(StackKey::Qualified(group));
                        }
                    }
                }
            }
        }
        Some(StackKey::Entry(reference.clone()))
    }
}

pub(super) struct Applied {
    scope: Stat,
    operation: ModifierOperation,
    amount: i32,
}

impl Applied {
    pub(super) fn adjustment(&self, key: &str) -> Option<(ModifierOperation, f64)> {
        let matches = match self.scope {
            Stat::ArmorClass => key == "armor.class",
            Stat::Walk => key == "movement.walk",
            Stat::AllSpeeds => key.starts_with("movement."),
            Stat::Acrobatics => key == "skill.acrobatics",
            Stat::Concentration => key == "save.concentration",
            Stat::WeaponAttack
            | Stat::WeaponDamage
            | Stat::WeaponProficiency
            | Stat::DefenseArmorClass => false,
        };
        let value = f64::from(self.amount);
        let amount = if self.operation == ModifierOperation::Multiply {
            value / 100.0
        } else {
            value
        };
        matches.then_some((self.operation, amount))
    }
}

pub(super) fn evaluate(
    effects: &[Effect],
    statistics: &mut RuntimeStatistics,
) -> Result<Vec<(Option<QualifiedRule>, Vec<Applied>)>> {
    let facts = Facts::new(statistics);
    let mut counted = BTreeSet::new();
    let mut contributions = Vec::with_capacity(effects.len());
    for effect in effects {
        let mut rows = Vec::new();
        let first = effect.stack_key().is_some_and(|key| counted.insert(key));
        let rule = effect.rule().filter(|_| first);
        if let Some(def) = &effect.definition
            && first
            && rule != Some(QualifiedRule::Haste)
        {
            for row in &def.contributions {
                let amount = row
                    .value
                    .as_ref()
                    .map(|expr| expr.evaluate(&facts))
                    .transpose()
                    .map_err(|_| {
                        Problem::conflict("Manca il valore autorevole per valutare l’effetto.")
                    })?
                    .unwrap_or(0);
                if row.stat == Stat::Concentration {
                    // This is the situational bonus only. Ordinary Constitution saves keep their value.
                    statistics
                        .values
                        .entry("save.concentration".into())
                        .or_insert_with(|| DerivedValue {
                            base: 0.0,
                            value: 0.0,
                            unit: None,
                            contributions: Vec::new(),
                            override_value: None,
                        });
                }
                rows.push(Applied {
                    scope: row.stat,
                    operation: match row.operation {
                        Operation::Add => ModifierOperation::Add,
                        Operation::Minimum => ModifierOperation::Minimum,
                        Operation::MultiplyPercent => ModifierOperation::Multiply,
                        Operation::Advantage => ModifierOperation::Advantage,
                        Operation::Grant => {
                            return Err(Problem::conflict(
                                "Il contributo d’inventario richiede un contesto d’arma.",
                            ));
                        }
                    },
                    amount,
                });
            }
        }
        contributions.push((rule, rows));
    }
    Ok(contributions)
}

pub(in crate::platform) fn attach_activation(
    state: &mut Value,
    reference: &EntryRef,
    definition: &Definition,
    duration: Option<Duration>,
) -> Result<Uuid> {
    if definition.trigger != Trigger::Activate {
        return Err(Problem::bad(
            "Questa fonte non ha un’attivazione volontaria.",
        ));
    }
    let mut effects = decode_effects(state.get("effects"))?;
    if effects.iter().any(|e| {
        e.reference.as_ref() == Some(reference)
            && e.definition
                .as_ref()
                .is_some_and(|d| d.trigger == Trigger::Activate)
    }) {
        return Err(Problem::conflict("Questa capacità è già attiva."));
    }
    let id = Uuid::new_v4();
    effects.push(Effect {
        id,
        name: String::new(),
        description: String::new(),
        reference: Some(reference.clone()),
        source_release_id: None,
        operational: true,
        concentration: false,
        concentration_id: None,
        declared_modifiers: vec![],
        summon_resistance: None,
        condition: None,
        duration,
        item_control: None,
        timed_item: None,
        definition: Some(definition.clone()),
        exhaustion: None,
        lifecycle: None,
        physical_bonus_nonce: None,
        item_curse: None,
        restrict_movement_and_actions: false,
        forced_incapacitation: false,
        whole_target_inside: false,
        suppressed_by: Default::default(),
        suppression_source: false,
        antimagic_area_immune: false,
        cast_origin: None,
    });
    state["effects"] = json!(effects);
    Ok(id)
}

pub(in crate::platform) fn end_activation(state: &mut Value, reference: &EntryRef) -> Result<()> {
    let mut effects = decode_effects(state.get("effects"))?;
    let i = effects
        .iter()
        .position(|e| {
            e.reference.as_ref() == Some(reference)
                && e.definition
                    .as_ref()
                    .is_some_and(|d| d.trigger == Trigger::Activate)
        })
        .ok_or_else(Problem::missing)?;
    effects.remove(i);
    state["effects"] = json!(effects);
    Ok(())
}

pub(in crate::platform) fn active_activations(
    state: &Value,
) -> Result<Vec<(EntryRef, Definition)>> {
    Ok(decode_effects(state.get("effects"))?
        .into_iter()
        .filter_map(|e| {
            Some((
                e.reference?,
                e.definition.filter(|d| d.trigger == Trigger::Activate)?,
            ))
        })
        .collect())
}

pub(in crate::platform) fn activation_incapacitated(state: &Value) -> Result<bool> {
    let effects = decode_effects(state.get("effects"))?;
    Ok(incapacitated(&effects)
        || effects
            .iter()
            .any(|effect| !effect.suppressed() && effect.restrict_movement_and_actions))
}

fn incapacitated(effects: &[Effect]) -> bool {
    effects
        .iter()
        .filter_map(Effect::rule)
        .filter_map(QualifiedRule::condition)
        .any(Condition::prevents_actions)
}

pub(super) fn end_incompatible(effects: &mut Vec<Effect>) -> Vec<Effect> {
    let cannot_act = incapacitated(effects);
    let facts = Facts {
        modifiers: [None; 6],
        incapacitated: cannot_act.into(),
    };
    let mut ended = Vec::new();
    effects.retain(|e| {
        let invalid = (cannot_act && super::timed_items::ends_on_incapacitated(e))
            || e.definition
                .as_ref()
                .and_then(|d| d.requires.as_ref())
                .is_some_and(|p| p.evaluate(&facts) == Truth::False);
        if invalid {
            ended.push(e.clone());
        }
        !invalid
    });
    ended
}

pub(super) fn applied_definition(data: Value) -> Result<Definition> {
    let definition: Definition = serde_json::from_value(data)
        .map_err(|_| Problem::bad("Definizione di regola non valida."))?;
    definition.validate().map_err(Problem::bad)?;
    if definition.trigger != Trigger::EffectApplied {
        return Err(Problem::bad(
            "Questa capacità richiede il comando di attivazione.",
        ));
    }
    Ok(definition)
}

pub(super) async fn hydrate(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Option<Uuid>,
    before: Option<&Effect>,
    next: &mut Effect,
) -> Result<()> {
    if before.is_some_and(|old| {
        old.operational
            && old.source_release_id.is_some()
            && old
                .lifecycle
                .as_ref()
                .is_some_and(lifecycle::Lifecycle::has_defenses)
            && old.concentration_id != next.concentration_id
    }) {
        return Err(Problem::conflict(
            "La difesa conserva il collegamento alla concentrazione stabilito dal lancio.",
        ));
    }
    let Some(reference) = &next.reference else {
        return Ok(());
    };
    let previous = before.filter(|old| old.reference.as_ref() == Some(reference));
    if let Some(old) = previous.filter(|old| old.operational) {
        next.definition = old.definition.clone();
        next.source_release_id = old.source_release_id;
        next.lifecycle = old.lifecycle.clone();
        next.suppression_source = old.suppression_source;
        next.antimagic_area_immune = old.antimagic_area_immune;
        next.cast_origin = old.cast_origin;
        next.restrict_movement_and_actions = old.restrict_movement_and_actions;
        next.forced_incapacitation = old.forced_incapacitation;
    } else {
        // A transcribed effect becomes operational on confirmation, possibly after its pack
        // has left the campaign lock. In that case the existing sheet pin selects the release.
        let pinned_character = previous.and(character);
        let data: Option<(Option<Value>,Option<Value>,bool,bool,bool,bool)> = sqlx::query_as(
            "WITH source AS (
                SELECT e.release_id, 1 AS priority FROM grimoria.campaign_catalog_entries e
                WHERE e.campaign_id=$1 AND (e.pack_id,e.version,e.entry_id,e.revision)=($2,$3,$4,$5)
                UNION ALL
                SELECT p.release_id, 0 FROM grimoria.catalog_references p JOIN grimoria.catalog_releases r ON r.id=p.release_id
                WHERE p.campaign_id=$1 AND p.character_id=$6 AND (r.pack_id,r.version,p.entry_id,p.revision)=($2,$3,$4,$5)
            ) SELECT e.entry#>'{data,rules}',e.entry#>'{data,effectLifecycle}',
                e.entry#>'{data,magicSuppression}' IS NOT NULL,
                COALESCE(e.entry#>'{data,antimagicAreaImmune}' = 'true'::jsonb,false),
                COALESCE(e.entry#>>'{data,castEffectWindow,on}' = 'willing',false),
                e.entry#>'{data,castEffectWindow}' IS NOT NULL
              FROM source s JOIN grimoria.catalog_entry_details e
              ON e.release_id=s.release_id AND e.entry_id=$4 AND e.revision=$5 ORDER BY s.priority LIMIT 1")
            .bind(campaign).bind(&reference.pack_id).bind(&reference.pack_version).bind(&reference.entry_id)
            .bind(reference.revision).bind(pinned_character).fetch_optional(&mut **tx).await?;
        if let Some((
            rules,
            effect,
            suppression_source,
            antimagic_area_immune,
            requires_consent,
            cast_window,
        )) = data
        {
            require_willing_attestation(requires_consent, false)?;
            next.suppression_source = suppression_source;
            next.antimagic_area_immune = antimagic_area_immune;
            next.definition = rules.map(applied_definition).transpose()?;
            next.lifecycle = effect.map(lifecycle::definition).transpose()?;
            if cast_window
                && next
                    .lifecycle
                    .as_ref()
                    .is_some_and(lifecycle::Lifecycle::has_next_physical_bonus)
            {
                return Err(Problem::conflict(
                    "Applica i dadi monouso di questa fonte dal lancio, con il suo esito e la sua durata.",
                ));
            }
        }
    }
    if next
        .lifecycle
        .as_ref()
        .is_some_and(lifecycle::Lifecycle::has_next_physical_bonus)
    {
        next.physical_bonus_nonce = if let Some(previous) = before.filter(|effect| {
            effect
                .lifecycle
                .as_ref()
                .is_some_and(lifecycle::Lifecycle::has_next_physical_bonus)
        }) {
            previous.physical_bonus_nonce
        } else {
            Some(Uuid::new_v4())
        };
    }
    if next.definition.is_some() && next.condition.is_some() {
        return Err(Problem::bad(
            "Applica la condizione con una propria istanza di effetto.",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn value(n: f64) -> DerivedValue {
        DerivedValue {
            base: n,
            value: n,
            unit: None,
            contributions: Vec::new(),
            override_value: None,
        }
    }

    #[test]
    fn armor_floor_applies_after_additions_in_both_orders_without_exposing_a_hidden_source() {
        let effect = |name, op, n| {
            json!({"id":Uuid::new_v4(),"operational":true,"reference":{
            "entryId":format!("spell.atelier.{name}"),"packId":"homebrew.atelier","packVersion":"1.0.0","revision":1},
            "definition":{"version":1,"trigger":"effectApplied","contributions":[{"stat":"armor.class","operation":op,
                "value":{"op":"constant","value":n}}]}})
        };
        let floor = effect("soft-ward", "minimum", 16);
        let bonus = effect("shieldward", "add", 2);
        for effects in [json!([floor, bonus]), json!([bonus, floor])] {
            for (base, expected) in [(12., 16.), (18., 20.)] {
                let mut stats = RuntimeStatistics::default();
                stats.values.insert("armor.class".into(), value(base));
                apply_statistics(&mut stats, &json!({"effects":effects}), &[]).unwrap();
                let ac = &stats.values["armor.class"];
                assert_eq!(ac.value, expected);
                assert!(ac.contributions.is_empty());
            }
        }
    }

    #[test]
    fn compares_exact_legacy_and_declared_effects_in_both_stacking_orders() {
        for (slug, stat, amount) in [
            ("shield", "armor.class", 5),
            ("longstrider", "movement.all", 10),
        ] {
            let key = if stat == "movement.all" {
                "movement.fly"
            } else {
                stat
            };
            for edition in ["2014", "2024"] {
                let effect = |version, revision, declared| {
                    let mut row = json!({"id":Uuid::new_v4(),"operational":true,"reference":{
                        "entryId":format!("spell.phb-{edition}.n-1-{slug}"),"packId":format!("official.phb-{edition}"),
                        "packVersion":version,"revision":revision}});
                    if declared {
                        row["definition"] = json!({"version":1,"trigger":"effectApplied",
                            "contributions":[{"stat":stat,"operation":"add","value":{"op":"constant","value":amount}}]});
                    }
                    row
                };
                let old = effect("1.3.0", 3, false);
                let migrated = effect("1.4.0", 4, true);
                let current = effect("1.5.0", 5, true);
                for effects in [
                    json!([old]),
                    json!([migrated]),
                    json!([current]),
                    json!([old, migrated]),
                    json!([migrated, old]),
                    json!([old, current]),
                    json!([current, old]),
                    json!([migrated, current]),
                    json!([current, migrated]),
                ] {
                    let mut stats = RuntimeStatistics::default();
                    stats.values.insert(key.to_owned(), value(12.0));
                    apply_statistics(&mut stats, &json!({"effects":effects}), &[]).unwrap();
                    assert_eq!(
                        stats.values[key].value,
                        12.0 + f64::from(amount),
                        "{edition} {slug}: {effects}"
                    );
                    assert!(
                        stats.values[key].contributions.is_empty(),
                        "secret origin must remain hidden"
                    );
                }
                let unreviewed = effect("1.5.0", 6, true);
                let effects = json!({"effects":[old, unreviewed]});
                let mut stats = RuntimeStatistics::default();
                stats.values.insert(key.to_owned(), value(12.0));
                apply_statistics(&mut stats, &effects, &[]).unwrap();
                assert_eq!(stats.values[key].value, 12.0 + 2.0 * f64::from(amount));
            }
        }
    }

    #[test]
    fn active_formula_reacts_to_ability_changes_and_condition_ends_only_its_source() {
        let doc: Value = serde_json::from_str(include_str!(
            "../../../../../../contracts/rules/fixtures/resonance.json"
        ))
        .unwrap();
        let mut def: Definition =
            serde_json::from_value(doc["entries"][0]["data"]["rules"].clone()).unwrap();
        def.requires = Some(
            serde_json::from_value(json!({"op":"not","term":{"op":"incapacitated"}})).unwrap(),
        );
        let reference = EntryRef {
            entry_id: "feature.testatelier.resonance".into(),
            pack_id: "demo.atelier".into(),
            pack_version: "1.0.0".into(),
            revision: 1,
        };
        let mut state = json!({"effects":[]});
        attach_activation(&mut state, &reference, &def, None).unwrap();
        assert!(attach_activation(&mut state, &reference, &def, None).is_err());
        for intelligence in [-1, 3, 5] {
            let mut stats = RuntimeStatistics::default();
            stats.values.insert("armor.class".into(), value(14.0));
            stats.values.insert(
                "ability.int.modifier".into(),
                value(f64::from(intelligence)),
            );
            apply_statistics(&mut stats, &state, &[]).unwrap();
            assert_eq!(
                stats.values["armor.class"].value,
                f64::from(14 + intelligence.max(1))
            );
        }
        let mut effects = decode_effects(state.get("effects")).unwrap();
        assert!(end_incompatible(&mut effects).is_empty());
        effects.push(
            serde_json::from_value(
                json!({"id":Uuid::new_v4(),"operational":true,"condition":"incapacitated"}),
            )
            .unwrap(),
        );
        assert_eq!(end_incompatible(&mut effects).len(), 1);
        assert!(end_incompatible(&mut effects).is_empty());
        assert_eq!(effects.len(), 1);
        assert!(activation_incapacitated(&json!({"effects":effects})).unwrap());
    }
}
