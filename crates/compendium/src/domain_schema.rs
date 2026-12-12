//! Mechanical data is validated against the same category definitions used by pack authors and Studio.
use std::{
    collections::{BTreeMap, HashSet},
    sync::{LazyLock, OnceLock},
};

use jsonschema::Validator;
use serde::Serialize;
use serde_json::Value;

use crate::{Entry, ValidationError};

#[path = "domains/operational.rs"]
mod operational;

pub const KINDS: &[&str] = &[
    "class",
    "subclass",
    "progression",
    "resource",
    "feature",
    "option",
    "species",
    "lineage",
    "trait",
    "background",
    "feat",
    "spell",
    "currency",
    "item",
    "weapon",
    "armor",
    "shield",
    "equipment",
    "magic-item",
    "creature",
    "vehicle",
    "npc",
    "action",
    "condition",
    "effect",
    "table",
    "rule",
    "setting",
    "adventure",
    "lore",
    "damage-type",
    "language",
    "skill",
    "proficiency",
];

pub const DATA_SCHEMA: &str =
    include_str!("../../../contracts/compendium/domains/data.schema.json");

static VALIDATORS: LazyLock<BTreeMap<&str, OnceLock<Validator>>> =
    LazyLock::new(|| KINDS.iter().map(|&kind| (kind, OnceLock::new())).collect());

fn validator(kind: &str) -> Option<&'static Validator> {
    Some(VALIDATORS.get(kind)?.get_or_init(|| {
        let mut schema: Value = serde_json::from_str(DATA_SCHEMA).expect("shipped JSON schema");
        schema["$ref"] = Value::String(format!("#/$defs/{kind}"));
        jsonschema::validator_for(&schema).expect("shipped category definition")
    }))
}

fn casting_choice_exists(data: &Value, id: &str) -> bool {
    let explicit = data["choices"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|group| group["id"] == id);
    let mut matching = explicit.collect::<Vec<_>>();
    let generated = id
        .strip_prefix("ability-increase-")
        .and_then(|n| n.parse::<usize>().ok())
        .filter(|n| id == format!("ability-increase-{n}"))
        .and_then(|n| n.checked_sub(1))
        .and_then(|n| data["abilityOptions"].get(n));
    if let Some(increase) = generated {
        return matching.is_empty() && increase["choose"] == 1;
    }
    let Some(group) = matching.pop() else {
        return false;
    };
    let Some(options) = group["options"].as_array() else {
        return false;
    };
    let ids = options
        .iter()
        .filter_map(|o| serde_json::from_value::<crate::builder::Ability>(o["id"].clone()).ok())
        .map(|ability| ability.key())
        .collect::<std::collections::BTreeSet<_>>();
    matching.is_empty()
        && group["min"] == 1
        && group["max"] == 1
        && !ids.is_empty()
        && ids.len() == options.len()
}

pub fn validate_data(kind: &str, data: &Value, path: &str) -> Vec<ValidationError> {
    if kind == "rule"
        && let Some(land) = data
            .pointer("/vehicleControl/land/target")
            .and_then(Value::as_str)
        && data
            .pointer("/vehicleControl/water/target")
            .and_then(Value::as_str)
            == Some(land)
    {
        return vec![ValidationError::new(
            format!("{path}/vehicleControl/water/target"),
            "duplicate_vehicle_proficiency",
            "Le competenze per veicoli terrestri e acquatici devono essere distinte.",
        )];
    }
    if data.get("grappleEscape").is_some() && (kind != "action" || data["economy"] != "action") {
        return vec![ValidationError::new(
            format!("{path}/grappleEscape"),
            "invalid_grapple_escape_cost",
            "La prova di fuga richiede un’azione con costo Azione.",
        )];
    }

    if matches!(kind, "feature" | "trait")
        && let Err(reason) = crate::builder::rest_proficiency_profile(data)
    {
        return vec![ValidationError::new(
            format!("{path}/restProficiencyChoice"),
            "invalid_rest_proficiency_choice",
            reason,
        )];
    }
    if kind == "spell"
        && data["effectLifecycle"]["tracksEffectState"] == true
        && data["duration"]["kind"] != "timed"
    {
        return vec![ValidationError::new(
            format!("{path}/effectLifecycle/tracksEffectState"),
            "invalid_effect_tracking_duration",
            "Il tracciamento di un effetto di incantesimo richiede una durata.",
        )];
    }
    if data.get("spellIdentification").is_some()
        && (kind != "spell"
            || data.pointer("/range/kind").and_then(Value::as_str) != Some("touch")
            || data.pointer("/duration/kind").and_then(Value::as_str) != Some("instantaneous"))
    {
        return vec![ValidationError::new(
            format!("{path}/spellIdentification"),
            "invalid_spell_identification",
            "L’identificazione richiede un incantesimo istantaneo con gittata Contatto.",
        )];
    }
    if data.get("objectToCreature").is_some()
        && (kind != "spell"
            || data["concentration"] != true
            || data
                .pointer("/transformation/concentrationCompletion")
                .and_then(Value::as_str)
                != Some("untilDispelled")
            || data.pointer("/range/kind").and_then(Value::as_str) != Some("distance"))
    {
        return vec![ValidationError::new(
            format!("{path}/objectToCreature"),
            "invalid_object_transformation",
            "L’oggetto deve essere il bersaglio di un incantesimo a distanza con stabilizzazione della forma.",
        )];
    }
    if data.get("createdObject").is_some()
        && (kind != "spell" || crate::magic::creation::Profile::read(data).is_none())
    {
        return vec![ValidationError::new(
            format!("{path}/createdObject"),
            "invalid_created_object_profile",
            "La creazione richiede livello, gittata, dimensioni e durate dei materiali valide.",
        )];
    }
    if data.get("creatureToObject").is_some()
        && (kind != "spell"
            || data["concentration"] != true
            || data
                .pointer("/transformation/concentrationCompletion")
                .and_then(Value::as_str)
                != Some("untilDispelled")
            || data.pointer("/range/kind").and_then(Value::as_str) != Some("distance")
            || crate::magic::timed_concentration_rounds(&data["duration"]) != Some(600)
            || data.get("castDurationSteps").is_some()
            || data.get("castEffectWindow").is_some())
    {
        return vec![ValidationError::new(
            format!("{path}/creatureToObject"),
            "invalid_object_transformation",
            "La forma oggetto richiede un incantesimo a distanza, un’ora di concentrazione e stabilizzazione.",
        )];
    }
    if data
        .pointer("/transformation/concentrationCompletion")
        .is_some()
        && (kind != "spell"
            || data["concentration"] != true
            || crate::magic::timed_concentration_rounds(&data["duration"]).is_none()
            || data.pointer("/transformation/activation").is_some()
            || data.pointer("/transformation/reselection").is_some())
    {
        return vec![ValidationError::new(
            format!("{path}/transformation/concentrationCompletion"),
            "invalid_form_concentration_completion",
            "La stabilizzazione richiede una trasformazione da incantesimo con durata a concentrazione.",
        )];
    }
    if kind != "spell" && data.pointer("/transformation/recipientEnd").is_some() {
        return vec![ValidationError::new(
            format!("{path}/transformation/recipientEnd"),
            "invalid_recipient_form_end",
            "Il termine da parte del destinatario richiede un effetto di incantesimo.",
        )];
    }
    if let Some(reselection) = data.pointer("/transformation/reselection")
        && (kind != "spell"
            || data.pointer("/transformation/activation").is_some()
            || reselection["targets"] == "caster"
                && data.pointer("/range/kind").and_then(Value::as_str) != Some("self"))
    {
        return vec![ValidationError::new(
            format!("{path}/transformation/reselection"),
            "invalid_form_reselection",
            "Il cambio di forma richiede un effetto di incantesimo. Una scelta riservata al lanciatore richiede gittata personale.",
        )];
    }
    if let Some(summon) = data.get("summon")
        && !serde_json::from_value::<crate::summons::Definition>(summon.clone())
            .is_ok_and(|definition| definition.valid_source(kind, data))
    {
        return vec![ValidationError::new(
            format!("{path}/summon"),
            "invalid_summon",
            "L’evocazione richiede la proprietà dell’oggetto o il lifecycle dell’incantesimo e modifiche univoche al blocco.",
        )];
    }
    if let Some(window) = data.get("castEffectWindow") {
        let applied = data
            .pointer("/rules/trigger")
            .is_some_and(|trigger| trigger == "effectApplied")
            || data.get("effectLifecycle").is_some();
        let concentrated = data["concentration"] == true
            || data["castDurationSteps"]
                .as_array()
                .is_some_and(|steps| steps.iter().any(|step| step["concentration"] == true));
        let independent_clock = window.get("until").is_some() || window.get("rounds").is_some();
        if !applied || independent_clock && concentrated {
            return vec![ValidationError::new(
                format!("{path}/castEffectWindow"),
                "invalid_effect_window",
                "La finestra richiede un effetto operativo. Il confine di turno indipendente richiede un effetto senza concentrazione.",
            )];
        }
    }
    for (index, grant) in data["spellGrants"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        if let Some(scaling) = grant.get("scaling")
            && !serde_json::from_value::<crate::magic::GrantScaling>(scaling.clone())
                .is_ok_and(|limits| limits.valid())
        {
            return vec![ValidationError::new(
                format!("{path}/spellGrants/{index}/scaling"),
                "invalid_spell_grant_scaling",
                "I livelli della classe e i massimi di spesa devono crescere a ogni gradino.",
            )];
        }
        if let Some(id) = grant["targetChoice"].as_str() {
            let mut groups = data["choices"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|group| group["id"] == id);
            let valid = groups
                .next()
                .and_then(|group| group["options"].as_array())
                .is_some_and(|options| {
                    !options.is_empty()
                        && options.iter().all(|option| {
                            option
                                .pointer("/entry/target")
                                .and_then(Value::as_str)
                                .is_some_and(|entry| entry.starts_with("spell."))
                        })
                });
            if !valid || groups.next().is_some() {
                return vec![ValidationError::new(
                    format!("{path}/spellGrants/{index}/targetChoice"),
                    "invalid_spell_choice",
                    "La concessione richiede un gruppo locale le cui opzioni identificano incantesimi.",
                )];
            }
        }
        if let Some(id) = grant["abilityChoice"].as_str()
            && !casting_choice_exists(data, id)
        {
            return vec![ValidationError::new(
                format!("{path}/spellGrants/{index}/abilityChoice"),
                "invalid_casting_choice",
                "La concessione richiede una scelta della stessa fonte con una sola caratteristica selezionabile.",
            )];
        }
    }
    for (index, option) in data["itemCasting"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        if option["baseLevel"].as_u64() > option["maxLevel"].as_u64() {
            return vec![ValidationError::new(
                format!("{path}/itemCasting/{index}/maxLevel"),
                "invalid_cast_range",
                "Il livello massimo è inferiore al livello iniziale.",
            )];
        }
    }
    if data.get("castReaction").is_some()
        && (data.pointer("/castingTime/unit").and_then(Value::as_str) != Some("reaction")
            || data.pointer("/castingTime/amount").and_then(Value::as_u64) != Some(1))
    {
        return vec![ValidationError::new(
            format!("{path}/castReaction"),
            "invalid_reaction_time",
            "La fonte richiede un tempo di lancio di una reazione.",
        )];
    }
    if let Some(steps) = data
        .pointer("/castTargetLimit/steps")
        .and_then(Value::as_array)
    {
        let character = data
            .pointer("/castTargetLimit/scale")
            .is_some_and(|s| s == "characterLevel");
        let (first, last) = if character {
            (Some(1), 20)
        } else {
            (data["level"].as_u64(), 9)
        };
        if steps.first().and_then(|s| s["at"].as_u64()) != first
            || steps
                .windows(2)
                .any(|s| s[1]["at"].as_u64() <= s[0]["at"].as_u64())
            || steps
                .last()
                .and_then(|s| s["at"].as_u64())
                .is_none_or(|n| n > last)
        {
            return vec![ValidationError::new(
                format!("{path}/castTargetLimit"),
                "invalid_cast_threshold",
                "Controlla la soglia iniziale, l’ordinamento e il livello massimo dei bersagli.",
            )];
        }
    }
    if let Some(steps) = data["castDurationSteps"].as_array() {
        let mut previous = data["level"].as_u64().unwrap_or(0);
        for (index, step) in steps.iter().enumerate() {
            let at = step["at"].as_u64().unwrap_or(0);
            if at <= previous {
                return vec![ValidationError::new(
                    format!("{path}/castDurationSteps/{index}/at"),
                    "invalid_cast_threshold",
                    "Le soglie devono crescere a partire dal livello base.",
                )];
            }
            previous = at;
        }
    }
    if kind == "spell"
        && data.get("magicSuppression").is_some()
        && (data["concentration"] != true
            || data["duration"]["kind"] != "timed"
            || data["castDurationSteps"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|step| step["concentration"] != true || step["duration"]["kind"] != "timed"))
    {
        return vec![ValidationError::new(
            format!("{path}/magicSuppression"),
            "missing_timed_concentration",
            "Una fonte di soppressione richiede una concentrazione con durata per ogni cerchia.",
        )];
    }
    if let Some(formula) = data.get("castFormula") {
        let validated = serde_json::from_value::<crate::magic::Formula>(formula.clone())
            .map_err(|_| "Formula del tiro fisico non valida.")
            .and_then(|formula| {
                let base = data["level"]
                    .as_u64()
                    .and_then(|n| u8::try_from(n).ok())
                    .ok_or("Livello base non valido.")?;
                formula.validate(base)
            });
        if let Err(message) = validated {
            return vec![ValidationError::new(
                format!("{path}/castFormula"),
                "invalid_cast_formula",
                message,
            )];
        }
    }
    if let Some(damage) = data.get("castDamageProfile") {
        let valid = data["level"]
            .as_u64()
            .and_then(|n| u8::try_from(n).ok())
            .zip(serde_json::from_value::<crate::magic::DamageProfile>(damage.clone()).ok())
            .is_some_and(|(base, profile)| profile.valid(base));
        if !valid
            || data.get("castFormula").is_some()
            || data["duration"]["kind"] != "instantaneous"
            || data["castDurationSteps"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|step| step["duration"]["kind"] != "instantaneous")
        {
            return vec![ValidationError::new(
                format!("{path}/castDamageProfile"),
                "invalid_cast_damage_profile",
                "Il profilo richiede componenti simultanee, una durata istantanea e soglie valide senza una seconda formula.",
            )];
        }
    }
    if matches!(
        kind,
        "magic-item" | "weapon" | "shield" | "armor" | "item" | "equipment"
    ) && let Some((index, _)) = data["modifiers"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .find(|(_, modifier)| modifier.get("condition").is_some())
    {
        return vec![ValidationError::new(
            format!("{path}/modifiers/{index}/condition"),
            "unsupported_item_modifier_condition",
            "I modificatori statici dell’equipaggiamento richiedono un valore incondizionato. Usare un predicato in rules per i contributi supportati degli oggetti magici.",
        )];
    }
    let attuned_base = (kind == "magic-item" && data["attunement"] == true)
        .then(|| data["base"]["target"].as_str())
        .flatten();
    if crate::semantic::requires_concrete_variant(data)
        && [
            "base",
            "weaponProfile",
            "weaponBonusAllocation",
            "modifiers",
        ]
        .iter()
        .any(|field| data.get(*field).is_some())
    {
        return vec![ValidationError::new(
            format!("{path}/variantSelection"),
            "variant_model_has_concrete_mechanics",
            "Le statistiche concrete e i modificatori sono definiti sulle varianti del modello.",
        )];
    }
    if let Some(raw) = data.get("timedItemEffect")
        && (data.get("charges").is_some()
            || !serde_json::from_value::<crate::rules::timed_items::Definition>(raw.clone())
                .is_ok_and(|rule| rule.valid()))
    {
        return vec![ValidationError::new(
            format!("{path}/timedItemEffect"),
            "invalid_timed_item_effect",
            "L’effetto a tempo richiede un uso autonomo, una durata supportata e benefici distinti.",
        )];
    }
    if data.get("boundCreatureCall").is_some()
        && (data.get("summon").is_some() || data.get("charges").is_some())
    {
        return vec![ValidationError::new(
            format!("{path}/boundCreatureCall"),
            "incompatible_bound_creature_call",
            "Il richiamo richiede una creatura associata e usa l’azione del portatore.",
        )];
    }
    for (field, valid) in [
        (
            "itemCurse",
            data.get("itemCurse").map(|raw| {
                serde_json::from_value::<crate::rules::ItemCurse>(raw.clone())
                    .is_ok_and(|rule| attuned_base.is_some_and(|base| rule.valid_for(base)))
            }),
        ),
        (
            "itemDamageDefense",
            data.get("itemDamageDefense").map(|raw| {
                serde_json::from_value::<crate::rules::ItemDamageDefense>(raw.clone())
                    .is_ok_and(|rule| attuned_base.is_some_and(|base| rule.valid_for(base)))
            }),
        ),
        (
            "removesItemCurses",
            data.get("removesItemCurses").map(|raw| {
                kind == "spell"
                    && data["concentration"] != true
                    && data["range"]["kind"] == "touch"
                    && data["duration"]["kind"] == "instantaneous"
                    && !["rules", "effectLifecycle"]
                        .iter()
                        .any(|field| data.get(*field).is_some())
                    && serde_json::from_value::<crate::rules::RemoveItemCurses>(raw.clone())
                        .is_ok_and(|rule| rule.version == 1)
            }),
        ),
    ] {
        if valid == Some(false) {
            return vec![ValidationError::new(
                format!("{path}/{field}"),
                "invalid_item_curse_rule",
                "La regola richiede una versione supportata e una fonte compatibile.",
            )];
        }
    }
    if let Some(redirection) = data.get("attackRedirection") {
        let valid = kind == "magic-item"
            && data["base"]["target"]
                .as_str()
                .is_some_and(|target| target.starts_with("shield."))
            && serde_json::from_value::<crate::rules::AttackRedirection>(redirection.clone())
                .is_ok_and(|definition| definition.valid());
        if !valid {
            return vec![ValidationError::new(
                format!("{path}/attackRedirection"),
                "invalid_attack_redirection",
                "La deviazione a 5 piedi richiede uno scudo magico con base concreta.",
            )];
        }
    }
    if let Some(allocation) = data.get("weaponBonusAllocation") {
        let valid = kind == "magic-item"
            && data["attunement"] == true
            && data["base"]["target"]
                .as_str()
                .is_some_and(|target| target.starts_with("weapon."))
            && serde_json::from_value::<crate::rules::WeaponBonusAllocation>(allocation.clone())
                .is_ok_and(|definition| definition.validate().is_ok())
            && !data["modifiers"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|modifier| {
                    matches!(
                        modifier["stat"].as_str(),
                        Some("attack" | "damage" | "armorClass")
                    )
                });
        if !valid {
            return vec![ValidationError::new(
                format!("{path}/weaponBonusAllocation"),
                "invalid_weapon_bonus_allocation",
                "La ripartizione richiede un’arma magica con base e sintonia. Il bonus a tiro, danno e CA è definito dalla ripartizione.",
            )];
        }
    }
    if let Some(rule) = data.get("rules") {
        if !crate::rules::within_limits(rule) {
            return vec![ValidationError::new(
                format!("{path}/rules"),
                "rule_complexity",
                "Definizione oltre i limiti di profondità o dimensione.",
            )];
        }
        let result = serde_json::from_value::<crate::rules::Definition>(rule.clone())
            .map_err(|_| "Versione, primitiva o parametri non validi.")
            .and_then(|definition| {
                if (definition.trigger == crate::rules::Trigger::ItemPassive)
                    != (kind == "magic-item")
                {
                    return Err("Il trigger d’inventario è riservato agli oggetti magici.");
                }
                if definition.requires_held_shield_context()
                    && !data["base"]["target"]
                        .as_str()
                        .is_some_and(|target| target.starts_with("shield."))
                {
                    return Err("Il contesto difensivo di impugnatura richiede uno scudo di base.");
                }
                definition.validate()
            });
        if let Err(message) = result {
            return vec![ValidationError::new(
                format!("{path}/rules"),
                "invalid_rule",
                message,
            )];
        }
    }
    let Some(schema) = validator(kind) else {
        return vec![ValidationError::new(
            path,
            "unknown_kind",
            format!("Categoria sconosciuta: {kind}"),
        )];
    };
    let mut errors: Vec<_> = schema
        .iter_errors(data)
        .map(|err| {
            ValidationError::new(
                format!("{path}{}", err.instance_path()),
                "domain_schema",
                err.masked().to_string(),
            )
        })
        .collect();
    if errors.is_empty() {
        check_semantics(data, path, &mut errors);
        if kind == "vehicle" {
            check_vehicle(data, path, &mut errors);
        }
        if kind == "table"
            && let Err(issue) = crate::physical_lookup::PhysicalLookup::from_data(data, path)
        {
            errors.push(issue);
        }
    }
    errors
}

fn check_vehicle(data: &Value, path: &str, errors: &mut Vec<ValidationError>) {
    for (id, weapon) in data["siegeWeapons"].as_object().into_iter().flatten() {
        let attack = &weapon["attack"];
        if attack["normalRangeFeet"].as_u64() > attack["longRangeFeet"].as_u64() {
            errors.push(ValidationError::new(
                format!("{path}/siegeWeapons/{id}/attack/longRangeFeet"),
                "domain_value",
                "La gittata lunga deve comprendere la gittata normale.",
            ));
        }
    }
}

fn pointer_child(parent: &str, key: &str) -> String {
    format!("{parent}/{}", key.replace('~', "~0").replace('/', "~1"))
}

fn walk(data: &Value, path: &str, visit: &mut impl FnMut(&Value, &str)) {
    match data {
        Value::Array(values) => {
            for (index, value) in values.iter().enumerate() {
                walk(value, &format!("{path}/{index}"), visit);
            }
        }
        Value::Object(object) => {
            visit(data, path);
            for (key, value) in object {
                walk(value, &pointer_child(path, key), visit);
            }
        }
        _ => {}
    }
}

/// All catalog references in category-specific mechanics use a target property.
/// The validator checks target kinds; the pack resolver checks existence and dependency ownership.
pub fn references(data: &Value) -> Vec<(String, String)> {
    let mut result = Vec::new();
    walk(data, "", &mut |node, path| {
        if let Some(target) = node.get("target").and_then(Value::as_str) {
            result.push((format!("{path}/target"), target.to_owned()));
        }
    });
    result
}

pub(crate) fn check_source_edition(
    entry: &Entry,
    edition: &str,
    path: &str,
    errors: &mut Vec<ValidationError>,
) {
    if edition == "2014" || !matches!(entry.kind.as_str(), "class" | "subclass") {
        return;
    }
    for (level, row) in entry.data["levels"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        for (index, declaration) in row["featChoices"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            if declaration["requiresPolicy"] == "legacyAsiFeats" {
                errors.push(ValidationError::new(
                    format!("{path}/levels/{level}/featChoices/{index}/requiresPolicy"),
                    "invalid_legacy_feat_edition",
                    "L’alternativa tra aumento di caratteristica e talento richiede una fonte di edizione 2014.",
                ));
            }
        }
    }
}

pub(crate) fn choice_requires_language_permission(group: &Value) -> bool {
    group["options"].as_array().is_some_and(|options| {
        options.iter().any(|option| {
            option["requiresLanguagePermission"] == true
                || option["choices"].as_array().is_some_and(|children| {
                    children.iter().any(choice_requires_language_permission)
                })
        })
    })
}

fn check_semantics(data: &Value, root: &str, errors: &mut Vec<ValidationError>) {
    let mut report = |path: String, message: &str| {
        errors.push(ValidationError::new(path, "domain_value", message));
    };
    walk(data, "", &mut |node, path| {
        if choice_requires_language_permission(node)
            && let Some(options) = node["options"].as_array()
        {
            let mut ids = HashSet::new();
            for (index, option) in options.iter().enumerate() {
                if let Some(id) = option["id"].as_str()
                    && !ids.insert(id)
                {
                    report(
                        format!("{root}{path}/options/{index}/id"),
                        "I gruppi con permessi linguistici richiedono identificativi di opzione distinti.",
                    );
                }
            }
        }
    });
    if let Some(profile) = data.get("armorTraining")
        && !crate::builder::armor_training::valid_definition(profile)
    {
        report(
            format!("{root}/armorTraining/proficiencies"),
            "Ogni categoria di addestramento richiede un riferimento distinto.",
        );
    }
    operational::charges(&data["charges"], root, &mut report);
    operational::scene_quantities(data, root, &mut report);
    operational::resource_conversions(data, root, &mut report);
    operational::action_economy(&data["statBlock"], root, &mut report);
    let stats = &data["statBlock"];
    if let Some(cone) = stats.get("magicSuppressionCone") {
        let trigger = &cone["trigger"];
        let section = if trigger["kind"] == "bonusAction" {
            "bonusActions"
        } else {
            "traits"
        };
        let exists = |section: &str, index: &Value| {
            index
                .as_u64()
                .and_then(|i| usize::try_from(i).ok())
                .and_then(|i| stats[section].get(i))
                .is_some()
        };
        if !exists(section, &trigger["index"]) {
            report(
                format!("{root}/statBlock/magicSuppressionCone/trigger/index"),
                "Il cono richiede una capacità presente nel blocco statistiche.",
            );
        }
        if let Some(rays) = cone.get("ownRays")
            && (!exists("actions", &rays["actionIndex"])
                || !exists("legendaryActions", &rays["legendaryIndex"]))
        {
            report(
                format!("{root}/statBlock/magicSuppressionCone/ownRays"),
                "I raggi richiedono le azioni dichiarate nel blocco statistiche.",
            );
        }
    }
    let reduction = &data["restReduction"];
    if let Some(minimum) = reduction["minimumAmount"].as_u64()
        && reduction["maximumAmount"]
            .as_u64()
            .is_some_and(|maximum| minimum > maximum)
    {
        report(
            format!("{root}/restReduction/minimumAmount"),
            "L’importo fisico minimo della riduzione deve rientrare nel massimo dichiarato.",
        );
    }
    if let Some(remedies) = reduction["restorableByMagic"].as_array() {
        let mut targets = HashSet::new();
        for (index, remedy) in remedies.iter().enumerate() {
            if let Some(target) = remedy["spell"]["target"].as_str()
                && !targets.insert(target)
            {
                report(
                    format!("{root}/restReduction/restorableByMagic/{index}/spell/target"),
                    "Ogni incantesimo può comparire una sola volta tra i rimedi della riduzione.",
                );
            }
        }
    }
    if let Some(asset) = data.pointer("/vtt/tokenAsset").and_then(Value::as_str)
        && !crate::archive::is_asset_path(asset)
    {
        report(
            format!("{root}/vtt/tokenAsset"),
            "Il token deve riferirsi a un asset del pacchetto.",
        );
    }
    for (sequence, key) in [
        ("/levels", "level"),
        ("/transformation/activation/levels", "at"),
    ] {
        let Some(levels) = data.pointer(sequence).and_then(Value::as_array) else {
            continue;
        };
        for (index, pair) in levels.windows(2).enumerate() {
            if pair[0][key]
                .as_f64()
                .zip(pair[1][key].as_f64())
                .is_some_and(|(earlier, later)| earlier >= later)
            {
                report(
                    format!("{root}{sequence}/{}/{key}", index + 1),
                    "I livelli devono essere univoci e in ordine crescente.",
                );
            }
        }
    }
    for (level_index, level) in data["levels"].as_array().into_iter().flatten().enumerate() {
        let mut alternative_groups = HashSet::new();
        for (index, declaration) in level["featChoices"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            let Some(target) = declaration["alternativeTo"].as_str() else {
                continue;
            };
            let mut matching = level["choices"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|group| group["id"] == target);
            let single_explicit_choice = matching.next().is_some_and(|group| {
                group["min"] == 1 && group["max"] == 1 && group["options"].is_array()
            }) && matching.next().is_none();
            if !single_explicit_choice || !alternative_groups.insert(target) {
                report(
                    format!("{root}/levels/{level_index}/featChoices/{index}/alternativeTo"),
                    "L’alternativa richiede un solo gruppo esplicito dello stesso livello con minimo e massimo 1.",
                );
            }
        }
    }
    walk(data, root, &mut |node, path| {
        let linked_equipment = matches!(
            node["kind"].as_str(),
            Some("gamingSet" | "equipmentFromProficiency"),
        );
        if linked_equipment && let Some(options) = node["options"].as_array() {
            let mut proficiencies = HashSet::new();
            for (index, option) in options.iter().enumerate() {
                if !proficiencies.insert(option["proficiency"]["target"].as_str()) {
                    report(
                        format!("{path}/options/{index}/proficiency"),
                        "Una competenza può corrispondere a un solo oggetto della dotazione.",
                    );
                }
            }
        }
        for field in [
            "options",
            "choices",
            "multiclassChoices",
            "replacements",
            "featChoices",
        ] {
            if !(field == "options" && linked_equipment)
                && let Some(rows) = node[field].as_array()
            {
                let mut ids = HashSet::new();
                for (i, row) in rows.iter().enumerate() {
                    // Scalar choice enums have their own schema uniqueness constraint.
                    if row.is_object() && !ids.insert(row["id"].as_str()) {
                        report(
                            format!("{path}/{field}/{i}/id"),
                            "Identificativo duplicato nel gruppo.",
                        );
                    }
                }
            }
        }
        if let Some(slots) = node["spellcasting"]["slots"].as_array() {
            let mut levels = HashSet::new();
            for (index, slot) in slots.iter().enumerate() {
                if !levels.insert(slot["level"].as_u64()) {
                    report(
                        format!("{path}/spellcasting/slots/{index}/level"),
                        "Un livello di slot può avere una sola progressione.",
                    );
                }
            }
        }
        if let Some(gains) = node["spellcasting"]["knownRepertoire"]["unrestricted"].as_array() {
            for (index, pair) in gains.windows(2).enumerate() {
                if pair[0]["level"].as_u64() >= pair[1]["level"].as_u64() {
                    report(
                        format!(
                            "{path}/spellcasting/knownRepertoire/unrestricted/{}/level",
                            index + 1
                        ),
                        "I livelli delle eccezioni devono essere univoci e in ordine crescente.",
                    );
                }
            }
        }
        if let (Some(min), Some(max)) = (node["min"].as_f64(), node["max"].as_f64())
            && (min > max
                || node["options"]
                    .as_array()
                    .is_some_and(|options| max > options.len() as f64))
        {
            report(
                format!("{path}/max"),
                "Numero di selezioni incompatibile con le opzioni disponibili.",
            );
        }
        if let (Some(n), Some(abilities)) = (node["choose"].as_f64(), node["abilities"].as_array())
            && n > abilities.len() as f64
        {
            report(
                format!("{path}/choose"),
                "La scelta supera le caratteristiche disponibili.",
            );
        }
        if let (Some(min), Some(max)) = (node["roll"]["min"].as_i64(), node["roll"]["max"].as_i64())
            && min > max
        {
            report(format!("{path}/roll/max"), "Intervallo di tiro invertito.");
        }
        if let (Some(cols), Some(rows)) = (node["columns"].as_array(), node["rows"].as_array()) {
            for (i, row) in rows.iter().enumerate() {
                if row["cells"]
                    .as_array()
                    .is_some_and(|cells| cells.len() != cols.len())
                {
                    report(
                        format!("{path}/rows/{i}/cells"),
                        "Il numero di celle deve corrispondere alle colonne.",
                    );
                }
            }
        }
    });
}

/// Input is an already authorized entry revision. Only these fields may cross
/// the VTT boundary; catalog stat blocks can contain hidden encounter details.
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatureToken<'a> {
    pub entry_id: &'a str,
    pub revision: i32,
    pub size: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token_asset: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub footprint: Option<TokenFootprint>,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct TokenFootprint {
    pub width: u64,
    pub height: u64,
}

pub fn creature_token(entry: &Entry) -> Option<CreatureToken<'_>> {
    if !matches!(entry.kind.as_str(), "creature" | "npc") {
        return None;
    }
    let vtt = &entry.data["vtt"];
    let footprint = vtt.get("footprint").and_then(|f| {
        Some(TokenFootprint {
            width: f["width"].as_u64()?,
            height: f["height"].as_u64()?,
        })
    });
    Some(CreatureToken {
        entry_id: &entry.id,
        revision: entry.revision,
        size: vtt["size"].as_str()?,
        token_asset: vtt["tokenAsset"].as_str(),
        footprint,
    })
}

#[cfg(test)]
#[path = "domains/tests.rs"]
mod tests;
