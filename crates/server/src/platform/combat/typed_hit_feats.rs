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
        transformation::object,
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
    subtotal_before_floor: Option<i32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Choice {
    source: EntryRef,
    hit: Option<HitChoice>,
    extra_critical_die: Option<ExtraDie>,
}

#[derive(Default, Deserialize, Serialize)]
struct Uses(BTreeMap<i32, BTreeSet<String>>);

impl Uses {
    fn read(participant: &Value) -> Result<Self> {
        if let Some(value) = participant.get(STATE) {
            return serde_json::from_value(value.clone()).map_err(|_| Problem::internal());
        }
        Ok(Self::default())
    }

    fn available(&self, visit: i32, key: &str) -> bool {
        self.0
            .get(&visit)
            .is_none_or(|sources| !sources.contains(key))
    }

    fn consume(&mut self, visit: i32, key: String) -> Result<()> {
        if !self.0.entry(visit).or_default().insert(key) {
            return Err(Problem::conflict(
                "Il beneficio del colpo è già stato usato in questo turno.",
            ));
        }
        Ok(())
    }
}

fn observed_visit(visit: Option<i32>, context: &rules::Context<'_>) -> Option<i32> {
    visit.filter(|visit| context.running && (1..=context.frontier).contains(visit))
}

async fn duration_available(
    tx: &mut Tx<'_>,
    context: &rules::Context<'_>,
    attacker: Uuid,
    visit: i32,
) -> Result<bool> {
    if visit == context.frontier {
        return Ok(true);
    }
    let elapsed: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM grimoria.combat_visits
         WHERE encounter_id=$1 AND visit>$2 AND visit<=$3 AND $4=ANY(members))",
    )
    .bind(context.encounter)
    .bind(visit)
    .bind(context.frontier)
    .bind(attacker)
    .fetch_one(&mut **tx)
    .await?;
    Ok(!elapsed)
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

impl Acquired {
    fn usage_key(&self) -> String {
        self.profile.exclusive_group.as_ref().map_or_else(
            || format!("entry:{}/{}", self.source.pack_id, self.source.entry_id),
            |group| format!("group:{group}"),
        )
    }

    fn automatic_critical(&self) -> bool {
        matches!(
            self.profile.on_critical,
            Some(Critical::AttacksAgainstAdvantage | Critical::TargetAttackDisadvantage)
        )
    }

    fn has_duration(&self) -> bool {
        self.profile.on_hit == Some(Hit::ReduceSpeedTenFeet) || self.automatic_critical()
    }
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
    fn attest_base(&mut self, amount: u32, subtotal: Option<i64>) -> Result<()> {
        if amount == 0 {
            let subtotal = subtotal
                .or(self.zero_based_subtotal)
                .filter(|total| *total <= 0)
                .ok_or_else(|| {
                    Problem::bad(
                        "Attesta il subtotale originale della componente prima della soglia zero.",
                    )
                })?;
            if self
                .zero_based_subtotal
                .is_some_and(|total| total != subtotal)
            {
                return Err(Problem::bad(
                    "I subtotali attestati per la componente sono diversi.",
                ));
            }
            self.zero_based_subtotal = Some(subtotal);
        } else if subtotal.is_some_and(|total| total != i64::from(amount)) {
            return Err(Problem::bad(
                "Il subtotale originale deve corrispondere al danno.",
            ));
        }
        Ok(())
    }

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
        self.attest_base(
            amount,
            rest.map(|rest| i64::from(rest) + i64::from(original)),
        )?;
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
    let Some((origin, visit)) = origin.and_then(|origin| {
        Some((
            origin,
            observed_visit(origin.observed_attack_visit(), context)?,
        ))
    }) else {
        return if choices.peek().is_none() {
            Ok(Vec::new())
        } else {
            Err(Problem::conflict(
                "Il beneficio richiede un colpo fisico registrato durante un turno effettivo.",
            ))
        };
    };
    if !context.actor.is_dm {
        return Err(Problem::forbidden());
    }
    let mut requested = BTreeMap::new();
    for (source, choice) in choices {
        if requested.insert(source, choice).is_some() {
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
    if object::is_effective(&participants[target_index]) {
        return if requested.is_empty() {
            Ok(Vec::new())
        } else {
            Err(Problem::conflict(
                "Il beneficio richiede un bersaglio in forma di creatura.",
            ))
        };
    }
    let character = uid(&participants[attacker], "characterId").ok_or_else(Problem::missing)?;
    let active = super::suppression::present(&participants[attacker]);
    let qualified = if active {
        acquired(tx, context, character).await?
    } else {
        Vec::new()
    };
    let original_parts: Vec<_> = parts.iter().map(PartInput::damage_part).collect();
    let qualified = qualified
        .into_iter()
        .filter(|rule| {
            original_parts
                .iter()
                .any(|part| part.damage_type == Some(rule.profile.damage_type))
        })
        .collect::<Vec<_>>();
    if requested
        .keys()
        .any(|source| !qualified.iter().any(|rule| &rule.source == source))
    {
        return Err(Problem::bad(
            "Scegli una fonte acquisita compatibile con il tipo di danno attestato.",
        ));
    }
    let mut uses = Uses::read(&participants[attacker])?;
    let timed_available = !qualified.iter().any(Acquired::has_duration)
        || duration_available(tx, context, origin.attacker, visit).await?;

    let mut selected_groups = BTreeMap::new();
    let mut automatic_groups = BTreeMap::new();
    for rule in &qualified {
        let Some(group) = &rule.profile.exclusive_group else {
            continue;
        };
        if requested.contains_key(&rule.source)
            && selected_groups
                .insert(group.clone(), rule.source.clone())
                .is_some()
        {
            return Err(Problem::bad(
                "Scegli una sola concessione dello stesso gruppo per questo colpo.",
            ));
        }
        if *critical && timed_available && rule.automatic_critical() {
            *automatic_groups.entry(group.clone()).or_insert(0_u32) += 1;
        }
    }
    if automatic_groups
        .iter()
        .any(|(group, count)| *count > 1 && !selected_groups.contains_key(group))
    {
        return Err(Problem::bad(
            "Scegli la fonte acquisita da usare per il critico.",
        ));
    }
    let mut adjustments = BTreeMap::<usize, Adjustment>::new();
    let mut results = Vec::new();
    let mut consumed = false;
    let original_subtotal = *basis == DamageBasis::Original && override_final.is_none();
    for rule in qualified {
        let group = rule.profile.exclusive_group.as_ref();
        if group
            .and_then(|group| selected_groups.get(group))
            .is_some_and(|source| *source != rule.source)
        {
            continue;
        }
        let chosen = requested.remove(&rule.source);
        if chosen
            .as_ref()
            .is_some_and(|choice| choice.hit.is_none() && choice.extra_critical_die.is_none())
            && !(rule.automatic_critical()
                && group
                    .and_then(|group| automatic_groups.get(group))
                    .is_some_and(|count| *count > 1))
        {
            return Err(Problem::bad(
                "Scegli un beneficio disponibile per la fonte.",
            ));
        }
        let mut detail = json!({"source":rule.source});
        let mut effects = Vec::new();
        if let Some(choice) = chosen.as_ref().and_then(|choice| choice.hit.as_ref()) {
            if rule.profile.on_hit != Some(choice.benefit()) {
                return Err(Problem::bad(
                    "La concessione non dichiara questo beneficio sul colpo.",
                ));
            }
            uses.consume(visit, rule.usage_key())?;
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
                HitChoice::ReduceSpeedTenFeet => {
                    if !timed_available {
                        return Err(Problem::conflict(
                            "Il turno seguente dell’attaccante è già iniziato.",
                        ));
                    }
                    effects.push(Consequence::ReduceSpeed);
                }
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
                || !original_parts
                    .get(die.part)
                    .is_some_and(|part| part.damage_type == Some(rule.profile.damage_type))
            {
                return Err(Problem::bad(
                    "Attesta il dado aggiuntivo del tipo dichiarato sul subtotale originale del critico.",
                ));
            }
            let adjustment = adjustments.entry(die.part).or_default();
            adjustment.attest_base(
                original_parts[die.part].amount,
                die.subtotal_before_floor.map(i64::from),
            )?;
            adjustment.difference += i64::from(die.face);
            detail["extraCriticalDie"] = json!(die);
        }
        if *critical && timed_available {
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
    let mut timing = BTreeMap::<(Uuid, i32), bool>::new();
    for attack in attacks.iter_mut() {
        let visit = observed_visit(
            attack
                .get("observedVisit")
                .and_then(Value::as_i64)
                .and_then(|visit| i32::try_from(visit).ok()),
            context,
        );
        let target = uid(attack, "targetId");
        let object_body = participants
            .iter()
            .any(|row| uid(row, "id") == target && object::is_effective(row));
        let melee = attack.get("physicalMelee").and_then(Value::as_bool) == Some(true);
        let fields = attack.as_object_mut().ok_or_else(Problem::internal)?;
        fields.remove("observedVisit");
        fields.remove("physicalMelee");
        fields.insert("retaliationEligible".into(), json!(melee && !object_body));
        let mut keep_link = melee;
        if let Some(visit) = visit
            && let Some(attacker) = uid(attack, "attackerId")
            && let Some(participant) = participants
                .iter()
                .find(|row| uid(row, "id") == Some(attacker))
            && let Some(character) = uid(participant, "characterId")
            && super::suppression::present(participant)
        {
            if let std::collections::btree_map::Entry::Vacant(slot) = lines.entry(character) {
                slot.insert(acquired(tx, context, character).await?);
            }
            let rules = &lines[&character];
            keep_link |= !rules.is_empty();
            if object_body && !rules.is_empty() {
                continue;
            }
            let uses = Uses::read(participant)?;
            let timed_available = if rules.iter().any(Acquired::has_duration) {
                let key = (attacker, visit);
                if let std::collections::btree_map::Entry::Vacant(slot) = timing.entry(key) {
                    slot.insert(duration_available(tx, context, attacker, visit).await?);
                }
                timing[&key]
            } else {
                true
            };
            let critical = attack["critical"] == true;
            let benefits: Vec<_> = rules
                .iter()
                .filter_map(|rule| {
                    let hit = rule
                        .profile
                        .on_hit
                        .filter(|hit| timed_available || *hit != Hit::ReduceSpeedTenFeet)
                        .is_some()
                        && uses.available(visit, &rule.usage_key());
                    let critical = critical
                        && rule
                            .profile
                            .on_critical
                            .filter(|critical| {
                                timed_available || *critical == Critical::ExtraTypedDamageDie
                            })
                            .is_some();
                    (hit || critical).then(|| {
                        json!({"source":rule.source,"name":rule.name,"profile":rule.profile,
                    "hitAvailable":hit,"criticalAvailable":critical})
                    })
                })
                .collect();
            if !benefits.is_empty() {
                attack["typedHitFeats"] = json!(benefits);
            }
        }
        if !keep_link {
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

        let mut extra = Adjustment::default();
        extra.attest_base(0, Some(-3)).unwrap();
        extra.difference += 5;
        assert_eq!(extra.amount(0), 2);
    }

    #[test]
    fn typed_hit_choice_follows_the_visit_and_exact_acquired_entry() {
        let key = "entry:custom.combat/feat.custom.physical-hit";
        let mut first = Uses::default();
        first.consume(7, key.into()).unwrap();
        first.consume(9, key.into()).unwrap();
        let persisted = json!({STATE: first});
        let restored = Uses::read(&persisted).unwrap();
        assert!(!restored.available(7, key));
        assert!(restored.available(8, key));
        assert!(!restored.available(9, key));
    }
}
