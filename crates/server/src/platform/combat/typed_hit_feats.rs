//! Benefits on the single transaction applying a linked physical attack.
pub(super) mod attack_mode;

use std::collections::{BTreeMap, BTreeSet};

use grimoria_compendium::{
    builder::EntryRef,
    hit_points::DamageBasis,
    rules::typed_hit_feat::{Critical, Hit, Profile},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{Tx, model::uid, retaliations::Origin, rules};
use crate::platform::{
    Problem, Result,
    builder::storage::sheet_references,
    game::{
        acquired_sheet_feature,
        effects::{
            combat::Edit,
            timing::{Anchor, Duration},
            typed_hit::Consequence,
        },
        hp::{Operation, PartInput},
    },
};

pub(super) const STATE: &str = "typedHitFeatUses";

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Size {
    Tiny,
    Small,
    Medium,
    Large,
    Huge,
    Gargantuan,
}

#[derive(Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum HitChoice {
    MoveFiveFeet {
        attacker_size: Size,
        target_size: Size,
        distance_feet: u8,
        destination_unoccupied: bool,
    },
    RerollDamageDie {
        part: usize,
        sides: u16,
        original_face: u16,
        new_face: u16,
        subtotal_without_die: Option<i32>,
    },
    ReduceSpeedTenFeet,
}

impl HitChoice {
    fn benefit(&self) -> Hit {
        match self {
            Self::MoveFiveFeet { .. } => Hit::MoveFiveFeet,
            Self::RerollDamageDie { .. } => Hit::RerollDamageDie,
            Self::ReduceSpeedTenFeet => Hit::ReduceSpeedTenFeet,
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ExtraDie {
    part: usize,
    sides: u16,
    face: u16,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Choice {
    source: EntryRef,
    hit: Option<HitChoice>,
    extra_critical_die: Option<ExtraDie>,
}

#[derive(Default, Deserialize, Serialize)]
struct Uses {
    visit: i32,
    sources: BTreeSet<(String, String)>,
}

impl Uses {
    fn at(participant: &Value, visit: i32) -> Result<Self> {
        if let Some(value) = participant.get(STATE) {
            let saved: Self =
                serde_json::from_value(value.clone()).map_err(|_| Problem::internal())?;
            if saved.visit == visit {
                return Ok(saved);
            }
        }
        Ok(Self {
            visit,
            sources: BTreeSet::new(),
        })
    }

    fn available(&self, source: &EntryRef) -> bool {
        !self
            .sources
            .contains(&(source.pack_id.clone(), source.entry_id.clone()))
    }

    fn consume(&mut self, source: &EntryRef) -> Result<()> {
        if !self
            .sources
            .insert((source.pack_id.clone(), source.entry_id.clone()))
        {
            return Err(Problem::conflict(
                "Il beneficio del colpo è già stato usato in questo turno.",
            ));
        }
        Ok(())
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Acquired {
    source: EntryRef,
    name: String,
    #[serde(skip)]
    release: Uuid,
    profile: Profile,
}

async fn acquired(
    tx: &mut Tx<'_>,
    context: &rules::Context<'_>,
    character: Uuid,
) -> Result<Vec<Acquired>> {
    let Some(report): Option<Value> = sqlx::query_scalar(
        "SELECT s.evaluation FROM grimoria.characters c
         JOIN grimoria.character_sheets s ON (s.campaign_id,s.character_id)=(c.campaign_id,c.id)
         WHERE (c.campaign_id,c.id)=($1,$2) AND c.status='active'",
    )
    .bind(context.campaign)
    .bind(character)
    .fetch_optional(&mut **tx)
    .await?
    else {
        return Ok(Vec::new());
    };
    let pins = sheet_references(
        tx,
        context.campaign,
        context.actor.account_id,
        context.actor.is_dm,
        character,
    )
    .await?;
    let sources: Vec<_> = pins
        .iter()
        .filter(|pin| {
            matches!(pin.kind.as_str(), "feat" | "feature" | "trait")
                && acquired_sheet_feature(pin, &report).is_some()
        })
        .collect();
    if sources.is_empty() {
        return Ok(Vec::new());
    }
    let rows: Vec<(Uuid, String, Value)> = sqlx::query_as(
        "SELECT p.release_id,p.entry_id,e.entry#>'{data,typedHitFeat}'
         FROM unnest($1::uuid[],$2::text[]) p(release_id,entry_id)
         JOIN grimoria.catalog_entry_details e USING(release_id,entry_id)
         WHERE e.entry#>'{data,typedHitFeat}' IS NOT NULL",
    )
    .bind(sources.iter().map(|pin| pin.release_id).collect::<Vec<_>>())
    .bind(
        sources
            .iter()
            .map(|pin| pin.entry_id.as_str())
            .collect::<Vec<_>>(),
    )
    .fetch_all(&mut **tx)
    .await?;
    let mut result = Vec::new();
    for (release, id, value) in rows {
        let source = sources
            .iter()
            .find(|pin| pin.release_id == release && pin.entry_id == id)
            .ok_or_else(Problem::internal)?;
        let profile: Profile = serde_json::from_value(value).map_err(|_| Problem::internal())?;
        profile.validate().map_err(|_| Problem::internal())?;
        result.push(Acquired {
            source: EntryRef {
                pack_id: source.pack_id.clone(),
                pack_version: source.pack_version.clone(),
                entry_id: source.entry_id.clone(),
                revision: source.revision,
            },
            name: source.name.clone(),
            release,
            profile,
        });
    }
    result.sort_by(|first, second| first.source.cmp(&second.source));
    Ok(result)
}

fn face_valid(sides: u16, face: u16) -> bool {
    sides >= 2 && (1..=sides).contains(&face)
}

#[derive(Default)]
struct Adjustment {
    zero_based_subtotal: Option<i64>,
    difference: i64,
}

impl Adjustment {
    fn reroll(
        &mut self,
        amount: u32,
        sides: u16,
        original: u16,
        new: u16,
        rest: Option<i32>,
    ) -> Result<()> {
        if !face_valid(sides, original) || !face_valid(sides, new) {
            return Err(Problem::bad(
                "Attesta un dado fisico dell’attacco e le due facce valide.",
            ));
        }
        let expected = rest.map(|rest| i64::from(rest) + i64::from(original));
        if amount == 0 {
            let expected = expected.filter(|total| *total <= 0).ok_or_else(|| {
                Problem::bad("Attesta il subtotale senza quel dado per una componente pari a zero.")
            })?;
            if self
                .zero_based_subtotal
                .is_some_and(|total| total != expected)
            {
                return Err(Problem::bad(
                    "I subtotali attestati per la componente sono diversi.",
                ));
            }
            self.zero_based_subtotal = Some(expected);
        } else if expected.is_some_and(|total| total != i64::from(amount)) {
            return Err(Problem::bad(
                "La faccia originale e il subtotale devono corrispondere al danno.",
            ));
        }
        self.difference += i64::from(new) - i64::from(original);
        Ok(())
    }

    fn amount(self, original: u32) -> i64 {
        self.zero_based_subtotal.unwrap_or(i64::from(original)) + self.difference
    }
}

pub(super) async fn apply(
    tx: &mut Tx<'_>,
    context: &rules::Context<'_>,
    participants: &mut [Value],
    target: Uuid,
    origin: Option<&Origin>,
    operation: &mut Operation,
    choices: Vec<Choice>,
    persist: bool,
) -> Result<Vec<Value>> {
    let mut choices = choices
        .into_iter()
        .map(|choice| (choice.source.clone(), choice))
        .peekable();
    let Some(origin) = origin.filter(|origin| {
        context.running && origin.observed_attack_visit() == Some(context.frontier)
    }) else {
        return if choices.peek().is_none() {
            Ok(Vec::new())
        } else {
            Err(Problem::conflict(
                "Il beneficio richiede il colpo fisico del turno effettivo.",
            ))
        };
    };
    if !context.actor.is_dm {
        return Err(Problem::forbidden());
    }
    let mut requested = BTreeMap::new();
    for (source, choice) in choices {
        if (choice.hit.is_none() && choice.extra_critical_die.is_none())
            || requested.insert(source, choice).is_some()
        {
            return Err(Problem::bad(
                "Scegli ciascuna fonte acquisita una sola volta.",
            ));
        }
    }
    let Operation::Damage {
        basis,
        parts,
        override_final,
        critical,
        ..
    } = operation
    else {
        return Ok(Vec::new());
    };
    let attacker = participants
        .iter()
        .position(|row| uid(row, "id") == Some(origin.attacker))
        .ok_or_else(Problem::missing)?;
    let target_index = participants
        .iter()
        .position(|row| uid(row, "id") == Some(target))
        .ok_or_else(Problem::missing)?;
    let character = uid(&participants[attacker], "characterId").ok_or_else(Problem::missing)?;
    let active = super::suppression::present(&participants[attacker]);
    let qualified = if active {
        acquired(tx, context, character).await?
    } else {
        Vec::new()
    };
    let mut uses = Uses::at(&participants[attacker], context.frontier)?;
    let original_parts: Vec<_> = parts.iter().map(PartInput::damage_part).collect();
    let mut adjustments = BTreeMap::<usize, Adjustment>::new();
    let mut results = Vec::new();
    let mut consumed = false;
    let original_subtotal = *basis == DamageBasis::Original && override_final.is_none();
    for rule in qualified {
        let chosen = requested.remove(&rule.source);
        let qualifies = original_parts
            .iter()
            .any(|part| part.amount > 0 && part.damage_type == Some(rule.profile.damage_type));
        if !qualifies {
            if chosen.is_some() {
                return Err(Problem::bad(
                    "Il danno attestato non comprende il tipo dichiarato dalla fonte.",
                ));
            }
            continue;
        }
        let mut detail = json!({"source":rule.source});
        let mut effects = Vec::new();
        if let Some(choice) = chosen.as_ref().and_then(|choice| choice.hit.as_ref()) {
            if rule.profile.on_hit != Some(choice.benefit()) {
                return Err(Problem::bad(
                    "La concessione non dichiara questo beneficio sul colpo.",
                ));
            }
            uses.consume(&rule.source)?;
            consumed = true;
            match *choice {
                HitChoice::MoveFiveFeet {
                    attacker_size,
                    target_size,
                    distance_feet,
                    destination_unoccupied,
                } => {
                    if distance_feet != 5
                        || !destination_unoccupied
                        || target_size as u8 > attacker_size as u8 + 1
                    {
                        return Err(Problem::bad(
                            "Attesta 5 piedi, destinazione libera e una taglia ammessa.",
                        ));
                    }
                }
                HitChoice::RerollDamageDie {
                    part,
                    sides,
                    original_face,
                    new_face,
                    subtotal_without_die,
                } => {
                    if !original_subtotal {
                        return Err(Problem::bad(
                            "Il ritiro richiede il subtotale originale del danno.",
                        ));
                    }
                    let amount = original_parts
                        .get(part)
                        .ok_or_else(Problem::missing)?
                        .amount;
                    adjustments.entry(part).or_default().reroll(
                        amount,
                        sides,
                        original_face,
                        new_face,
                        subtotal_without_die,
                    )?;
                }
                HitChoice::ReduceSpeedTenFeet => effects.push(Consequence::ReduceSpeed),
            }
            detail["hit"] = json!(choice);
        }
        let bonus = chosen
            .as_ref()
            .and_then(|choice| choice.extra_critical_die.as_ref());
        if let Some(die) = bonus {
            if !*critical
                || rule.profile.on_critical != Some(Critical::ExtraTypedDamageDie)
                || !original_subtotal
                || !face_valid(die.sides, die.face)
                || !original_parts.get(die.part).is_some_and(|part| {
                    part.amount > 0 && part.damage_type == Some(rule.profile.damage_type)
                })
            {
                return Err(Problem::bad(
                    "Attesta il dado aggiuntivo del tipo dichiarato sul subtotale originale del critico.",
                ));
            }
            adjustments.entry(die.part).or_default().difference += i64::from(die.face);
            detail["extraCriticalDie"] = json!(die);
        }
        if *critical {
            match rule.profile.on_critical {
                Some(Critical::AttacksAgainstAdvantage) => {
                    effects.push(Consequence::AttacksAgainstAdvantage)
                }
                Some(Critical::TargetAttackDisadvantage) => {
                    effects.push(Consequence::AttackDisadvantage)
                }
                _ => {}
            }
        }
        if persist && !effects.is_empty() {
            let mut applied = Vec::new();
            for consequence in effects {
                let duration = Duration::new(
                    context.encounter,
                    origin.attacker,
                    Some(character),
                    Anchor::TurnStart,
                    1,
                );
                applied.push(
                    rules::edit_effect(
                        tx,
                        context,
                        &mut participants[target_index],
                        Edit::ApplyTypedHit(
                            rule.source.clone(),
                            rule.release,
                            consequence,
                            duration,
                        ),
                        None,
                    )
                    .await?,
                );
            }
            detail["effects"] = json!(applied);
        }
        if detail.as_object().is_some_and(|object| object.len() > 1) {
            results.push(detail);
        }
    }
    if !requested.is_empty() {
        return Err(Problem::missing());
    }
    for (part, adjustment) in adjustments {
        parts[part].set_rolled_damage(adjustment.amount(original_parts[part].amount))?;
    }
    if persist && consumed {
        participants[attacker][STATE] = json!(uses);
    }
    Ok(results)
}

pub(super) async fn annotate_attacks(
    tx: &mut Tx<'_>,
    context: &rules::Context<'_>,
    participants: &[Value],
    attacks: &mut Vec<Value>,
) -> Result<()> {
    let mut lines = BTreeMap::<Uuid, Vec<Acquired>>::new();
    for attack in attacks.iter_mut() {
        let eligible_visit = attack.get("observedVisit").and_then(Value::as_i64)
            == Some(i64::from(context.frontier));
        let melee = attack.get("physicalMelee").and_then(Value::as_bool) == Some(true);
        let fields = attack.as_object_mut().ok_or_else(Problem::internal)?;
        fields.remove("observedVisit");
        fields.remove("physicalMelee");
        fields.insert("retaliationEligible".into(), json!(melee));
        if eligible_visit
            && let Some(participant) = participants
                .iter()
                .find(|row| uid(row, "id") == uid(attack, "attackerId"))
            && let Some(character) = uid(participant, "characterId")
            && super::suppression::present(participant)
        {
            if let std::collections::btree_map::Entry::Vacant(slot) = lines.entry(character) {
                slot.insert(acquired(tx, context, character).await?);
            }
            let uses = Uses::at(participant, context.frontier)?;
            let benefits: Vec<_> = lines[&character].iter().map(|rule| {
                json!({"source":rule.source,"name":rule.name,"profile":rule.profile,"hitAvailable":uses.available(&rule.source)})
            }).collect();
            if !benefits.is_empty() {
                attack["typedHitFeats"] = json!(benefits);
            }
        }
        if !melee && attack["typedHitFeats"].is_null() {
            attack["omit"] = json!(true);
        }
    }
    attacks.retain(|attack| attack["omit"] != true);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_hit_reroll_preserves_signed_damage_before_the_floor() {
        let mut low_total = Adjustment::default();
        low_total.reroll(3, 6, 6, 1, None).unwrap();
        assert_eq!(low_total.amount(3).max(0), 0);

        let mut zero_total = Adjustment::default();
        assert!(zero_total.reroll(0, 8, 2, 8, None).is_err());
        zero_total.reroll(0, 8, 2, 8, Some(-5)).unwrap();
        assert_eq!(zero_total.amount(0), 3);
    }

    #[test]
    fn typed_hit_choice_follows_the_visit_and_exact_acquired_entry() {
        let source = EntryRef {
            entry_id: "feat.custom.physical-hit".into(),
            pack_id: "custom.combat".into(),
            pack_version: "1.0.0".into(),
            revision: 1,
        };
        let mut first = Uses::at(&Value::Null, 7).unwrap();
        first.consume(&source).unwrap();
        let persisted = json!({STATE: first});
        assert!(!Uses::at(&persisted, 7).unwrap().available(&source));
        assert!(Uses::at(&persisted, 8).unwrap().available(&source));
    }
}
