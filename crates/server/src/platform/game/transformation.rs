use std::collections::{BTreeMap, BTreeSet};

use grimoria_compendium::{
    builder::{Contribution, DerivedValue, EntryRef, ModifierOperation, RuntimeStatistics},
    hit_points::{Defense, DefenseKind, HitPoints, Resolution, life::Life},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{Tx, effects};
use crate::platform::{
    Problem, Result,
    builder::storage::{SheetReference, pin_reference},
};

pub(in crate::platform) mod creature;
pub(in crate::platform::game) mod feature;

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Health {
    FormWithOverflow,
    FormTemporary,
    LevelTemporary,
    Retain,
}

#[derive(Clone, Copy, Ord, PartialOrd, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Retained {
    Alignment,
    Personality,
    CreatureType,
    HitDice,
    MentalAbilities,
    SkillAndSaveProficiencies,
    Memories,
    Speech,
    ClassFeatures,
    Languages,
    Feats,
}

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Gear {
    Melded,
    Retained,
    Chosen,
}

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum TargetSave {
    FailedSave,
    WillingOrFailedSave,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::platform) struct Definition {
    version: u8,
    hit_points: Health,
    retain: BTreeSet<Retained>,
    creature_type: String,
    equipment: Gear,
    #[serde(default)]
    blocks_casting: bool,
    #[serde(default)]
    blocks_speech: bool,
    #[serde(default)]
    excludes_zero_hp: bool,
    #[serde(default)]
    excludes_shapechangers: bool,
    #[serde(default)]
    ends_on_incapacitated: bool,
    #[serde(default)]
    ends_on_unconscious: bool,
    #[serde(default)]
    target_save: Option<TargetSave>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    activation: Option<feature::Activation>,
}

impl Definition {
    pub(in crate::platform) fn requires_save(&self) -> bool {
        self.target_save.is_some()
    }

    pub(in crate::platform) fn permits_willing(&self) -> bool {
        self.target_save == Some(TargetSave::WillingOrFailedSave)
    }

    pub(in crate::platform) fn requires_shapechanger_attestation(&self) -> bool {
        self.excludes_shapechangers
    }

    pub(in crate::platform) fn offers_temporary_choice(&self) -> bool {
        matches!(
            self.hit_points,
            Health::FormTemporary | Health::LevelTemporary
        )
    }

    pub(in crate::platform) async fn forms(
        &self,
        tx: &mut Tx<'_>,
        campaign: Uuid,
        challenge_limit: f64,
        search: &str,
        prohibited: &[String],
    ) -> Result<Value> {
        let rows: Vec<Value> = sqlx::query_scalar(
            "SELECT jsonb_build_object('name', label.summary->>'name',
                 'challenge', form.entry#>'{data,statBlock,challenge}',
                 'form', jsonb_build_object('entryId',form.entry_id,'packId',form.pack_id,
                      'packVersion',form.version,'revision',form.revision))
             FROM grimoria.campaign_catalog_entries form
             CROSS JOIN LATERAL grimoria.catalog_localized_entry(form.release_id,form.entry_id,'it') label
             WHERE form.campaign_id=$1 AND form.kind='creature'
               AND form.entry#>>'{data,statBlock,type}'=$3
               AND (form.entry#>>'{data,statBlock,challenge}')::double precision <= $2
               AND ($4='' OR position(lower($4) IN lower(label.summary->>'name'))>0)
               AND NOT EXISTS (
                   SELECT FROM jsonb_array_elements(form.entry#>'{data,statBlock,movement}') AS rate
                   WHERE rate->>'mode'=ANY($5)
               )
             ORDER BY label.summary->>'name',form.pack_id,form.entry_id LIMIT 80",
        )
        .bind(campaign)
        .bind(challenge_limit)
        .bind(&self.creature_type)
        .bind(search)
        .bind(prohibited)
        .fetch_all(&mut **tx)
        .await?;
        Ok(json!(rows))
    }
}

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum TempChoice {
    Keep,
    Replace,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::platform) struct Selection {
    form: EntryRef,
    temporary_choice: Option<TempChoice>,
    target_is_shapechanger: Option<bool>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    worn: BTreeSet<Uuid>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Movement {
    mode: String,
    feet: Option<f64>,
    equals: Option<String>,
}

#[derive(Clone, Deserialize, Serialize)]
struct Bonus {
    #[serde(alias = "ability")]
    name: String,
    bonus: i32,
}

#[derive(Clone, Deserialize, Serialize)]
struct DamageReference {
    target: String,
}

#[derive(Clone, Default, Deserialize, Serialize)]
struct Defenses {
    #[serde(default)]
    immunities: Vec<DamageReference>,
    #[serde(default)]
    resistances: Vec<DamageReference>,
    #[serde(default)]
    vulnerabilities: Vec<DamageReference>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Profile {
    #[serde(rename = "type")]
    creature_type: String,
    size: String,
    abilities: BTreeMap<String, u8>,
    #[serde(default)]
    movement: Vec<Movement>,
    armor_class: u32,
    hit_points: u32,
    challenge: f64,
    passive_perception: Option<u32>,
    #[serde(default)]
    saves: Vec<Bonus>,
    #[serde(default)]
    skills: Vec<Bonus>,
    #[serde(default)]
    defenses: Defenses,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
struct Reserve {
    current: u32,
    maximum: u32,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Active {
    effect_id: Uuid,
    form: EntryRef,
    release: Uuid,
    definition: Definition,
    profile: Profile,
    original: Option<Reserve>,
    owns_temporary: bool,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    worn: BTreeSet<Uuid>,
}

impl Active {
    pub(super) fn belongs_to(&self, effect: Uuid) -> bool {
        self.effect_id == effect
    }

    pub(super) fn read(value: Option<&Value>) -> Result<Option<Self>> {
        value
            .map(|value| serde_json::from_value(value.clone()).map_err(|_| Problem::internal()))
            .transpose()
    }

    pub(super) fn view(&self, references: &[SheetReference]) -> Value {
        let visible = references.iter().any(|pin| {
            pin.release_id == self.release
                && pin.pack_id == self.form.pack_id
                && pin.pack_version == self.form.pack_version
                && pin.entry_id == self.form.entry_id
                && pin.revision == self.form.revision
        });
        let mut view = json!({
            "effectId":self.effect_id,
            "hitPoints":self.definition.hit_points,
            "retained":self.definition.retain,
            "equipment":self.definition.equipment,
            "blocksCasting":self.definition.blocks_casting,
            "blocksSpeech":self.definition.blocks_speech,
        });
        if visible {
            view["form"] = json!(self.form);
        }
        view
    }

    pub(super) fn defenses(&self) -> Vec<Defense> {
        [
            (DefenseKind::Immunity, &self.profile.defenses.immunities),
            (DefenseKind::Resistance, &self.profile.defenses.resistances),
            (
                DefenseKind::Vulnerability,
                &self.profile.defenses.vulnerabilities,
            ),
        ]
        .into_iter()
        .flat_map(|(kind, references)| {
            references.iter().filter_map(move |reference| {
                let key = reference.target.rsplit('.').next()?;
                let damage_type = key.strip_prefix("damagetype-").unwrap_or(key);
                if !reference.target.starts_with("damage-type.") {
                    return None;
                }
                Some(Defense {
                    kind,
                    damage_type: serde_json::from_value(json!(damage_type)).ok(),
                    applicability: grimoria_compendium::hit_points::Applicability::Applies,
                })
                .filter(|defense| defense.damage_type.is_some())
            })
        })
        .collect()
    }
}

pub(in crate::platform) fn melds_equipment(state: &Value) -> Result<bool> {
    Ok(Active::read(state.get("transformation"))?
        .is_some_and(|active| active.definition.equipment == Gear::Melded))
}

pub(in crate::platform) fn require_equipment_available(state: &Value) -> Result<()> {
    if !equipment_available(state, None)? {
        return Err(Problem::conflict("L’oggetto è fuso con la forma corrente."));
    }
    Ok(())
}

pub(in crate::platform) fn equipment_available(state: &Value, id: Option<Uuid>) -> Result<bool> {
    Ok(
        Active::read(state.get("transformation"))?.is_none_or(|active| {
            active.definition.equipment == Gear::Retained
                || active.definition.equipment == Gear::Chosen
                    && id.is_some_and(|id| active.worn.contains(&id))
        }),
    )
}

pub(in crate::platform) fn blocks_casting(state: &Value) -> Result<bool> {
    Ok(Active::read(state.get("transformation"))?
        .is_some_and(|active| active.definition.blocks_casting))
}

pub(in crate::platform) fn project(state: &mut Value, references: &[SheetReference]) -> Result<()> {
    if let Some(active) = Active::read(state.get("transformation"))? {
        state["transformation"] = active.view(references);
    }
    if let Some(fields) = state.as_object_mut() {
        fields.remove("formKnowledge");
    }
    Ok(())
}

pub(in crate::platform::game) struct Start<'a> {
    pub campaign: Uuid,
    pub character: Uuid,
    pub owner: Uuid,
    pub effect: Uuid,
    pub definition: Definition,
    pub selected: &'a Selection,
}

async fn load_form(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    reference: &EntryRef,
    creature_type: &str,
) -> Result<(Uuid, Profile, Value)> {
    let (release, data): (Uuid, Value) = sqlx::query_as(
        "SELECT release_id, entry#>'{data,statBlock}'
         FROM grimoria.campaign_catalog_entries
         WHERE campaign_id=$1 AND pack_id=$2 AND version=$3 AND entry_id=$4 AND revision=$5
               AND kind='creature' AND entry#>>'{data,statBlock,type}'=$6",
    )
    .bind(campaign)
    .bind(&reference.pack_id)
    .bind(&reference.pack_version)
    .bind(&reference.entry_id)
    .bind(reference.revision)
    .bind(creature_type)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(Problem::missing)?;
    let profile = serde_json::from_value(data.clone()).map_err(|_| {
        Problem::conflict("Il blocco della forma non contiene le statistiche richieste.")
    })?;
    Ok((release, profile, data))
}

fn begin_form(
    state: &mut Value,
    selected: &Selection,
    mut active: Active,
    challenge_limit: f64,
    temporary_grant: u32,
) -> Result<()> {
    let source = &active.definition;
    if source.version != 1 {
        return Err(Problem::internal());
    }
    if source.equipment != Gear::Chosen && !selected.worn.is_empty() {
        return Err(Problem::bad(
            "La fonte non consente di indossare equipaggiamento nella forma.",
        ));
    }
    if source.excludes_shapechangers && selected.target_is_shapechanger != Some(false) {
        return Err(Problem::conflict(
            "Conferma che il bersaglio è idoneo alla trasformazione.",
        ));
    }
    if !source.offers_temporary_choice() && selected.temporary_choice.is_some() {
        return Err(Problem::bad(
            "La fonte non concede punti ferita temporanei.",
        ));
    }
    if state.get("transformation").is_some() {
        return Err(Problem::conflict(
            "Termina la trasformazione attiva prima di applicare un altro profilo.",
        ));
    }
    if active.profile.challenge > challenge_limit {
        return Err(Problem::conflict(
            "Il grado di sfida della forma supera il limite.",
        ));
    }
    let before = effects::exhaustion::hit_points(state)?;
    if source.excludes_zero_hp && before.current == 0 {
        return Err(Problem::conflict(
            "Il bersaglio a zero punti ferita non può assumere la forma.",
        ));
    }
    if source.hit_points == Health::FormWithOverflow {
        let raw: HitPoints =
            serde_json::from_value(state["hitPoints"].clone()).map_err(|_| Problem::internal())?;
        state["hitPoints"]["current"] = json!(active.profile.hit_points);
        state["hitPoints"]["maximum"] = json!(active.profile.hit_points);
        active.original = Some(Reserve {
            current: before.current,
            maximum: raw.maximum,
        });
    }
    if source.offers_temporary_choice() {
        let replace =
            before.temporary == 0 || selected.temporary_choice == Some(TempChoice::Replace);
        if before.temporary > 0 && selected.temporary_choice.is_none() {
            return Err(Problem::conflict(
                "Indica quali punti ferita temporanei conservare.",
            ));
        }
        if replace {
            state["hitPoints"]["temporary"] = json!(temporary_grant);
        }
        active.owns_temporary = replace && source.hit_points == Health::FormTemporary;
    }
    active.worn.clone_from(&selected.worn);
    state["transformation"] = json!(active);
    let effective = effects::exhaustion::hit_points(state)?;
    state["hitPoints"]["current"] = json!(effective.current);
    Ok(())
}

pub(super) async fn start(tx: &mut Tx<'_>, state: &mut Value, start: Start<'_>) -> Result<()> {
    let (release, profile, _) = load_form(
        tx,
        start.campaign,
        &start.selected.form,
        &start.definition.creature_type,
    )
    .await?;
    let level = state["level"]
        .as_u64()
        .filter(|level| *level > 0)
        .ok_or_else(|| Problem::conflict("Manca il livello per verificare la forma."))?;
    let temporary_grant = profile.hit_points;
    begin_form(
        state,
        start.selected,
        Active {
            effect_id: start.effect,
            form: start.selected.form.clone(),
            release,
            definition: start.definition,
            profile,
            original: None,
            owns_temporary: false,
            worn: BTreeSet::new(),
        },
        level as f64,
        temporary_grant,
    )?;
    pin_reference(
        tx,
        start.campaign,
        start.owner,
        start.character,
        release,
        &start.selected.form,
    )
    .await
}

fn finish(state: &mut Value, active: &Active) {
    if let Some(original) = active.original {
        state["hitPoints"]["maximum"] = json!(original.maximum);
        state["hitPoints"]["current"] = json!(original.current);
    }
    if active.owns_temporary {
        state["hitPoints"]["temporary"] = json!(0);
    }
    state
        .as_object_mut()
        .expect("sheet state")
        .remove("transformation");
}

pub(super) fn reconcile_effects(state: &mut Value, incapacitated: bool) -> Result<Option<Uuid>> {
    let Some(active) = Active::read(state.get("transformation"))? else {
        return Ok(None);
    };
    let id = active.effect_id.to_string();
    let knocks_out = incapacitated && active.definition.ends_on_incapacitated
        || active.definition.ends_on_unconscious && effects::is_unconscious(state)?;
    let rows = state["effects"]
        .as_array_mut()
        .ok_or_else(Problem::internal)?;
    let ended = if knocks_out {
        rows.retain(|row| row["id"] != id);
        true
    } else {
        !rows.iter().any(|row| row["id"] == id)
    };
    if !ended {
        return Ok(None);
    }
    finish(state, &active);
    let effective = effects::exhaustion::hit_points(state)?;
    state["hitPoints"]["current"] = json!(effective.current);
    Ok(Some(active.effect_id))
}

#[derive(Default)]
pub(in crate::platform) struct HealthChange {
    pub ended: bool,
    pub active: Option<Value>,
    pub stored_maximum: Option<u32>,
    pub life_resolution: Option<Resolution>,
}

pub(super) fn after_health(
    active: Option<&Active>,
    effects: Option<&Value>,
    resolution: &mut Resolution,
    replaces_temporary: bool,
    life: Life,
    critical: bool,
) -> Result<HealthChange> {
    let Some(active) = active else {
        return Ok(HealthChange::default());
    };
    let mut next = active.clone();
    if replaces_temporary {
        next.owns_temporary = false;
    }
    let mut result = HealthChange::default();
    if let Some(original) = active.original
        && resolution.after.current == 0
    {
        let maximum = effects::exhaustion::maximum(original.maximum, effects)?;
        let current = original.current.min(maximum);
        let overflow = resolution.excess_damage;
        let remaining = u64::from(current).saturating_sub(overflow) as u32;
        // The life transition sees only damage that reached the original body.
        let mut life_resolution = resolution.clone();
        life_resolution.before = HitPoints {
            current,
            maximum,
            temporary: 0,
        };
        life_resolution.after = HitPoints {
            current: remaining,
            maximum,
            ..resolution.after
        };
        life_resolution.total_damage = overflow;
        life_resolution.excess_damage = overflow.saturating_sub(u64::from(current));
        resolution.after = life_resolution.after;
        resolution.excess_damage = life_resolution.excess_damage;
        result.stored_maximum = Some(original.maximum);
        result.life_resolution = Some(life_resolution);
        result.ended = true;
    } else if active.definition.hit_points == Health::FormTemporary
        && resolution.after.temporary == 0
        || active.definition.ends_on_incapacitated
            && life.after_hit_points(resolution, critical).state
                != grimoria_compendium::hit_points::life::State::Healthy
    {
        if next.owns_temporary {
            resolution.after.temporary = 0;
        }
        result.ended = true;
    } else if replaces_temporary && active.owns_temporary {
        result.active = Some(json!(next));
    }
    Ok(result)
}

pub(super) fn remove_form_effect(rows: &mut Value, active: &Active) -> Result<()> {
    let id = active.effect_id.to_string();
    rows.as_array_mut()
        .ok_or_else(Problem::internal)?
        .retain(|row| row["id"] != id);
    Ok(())
}

const SKILLS: [(&str, &str); 18] = [
    ("acrobatics", "dex"),
    ("animal-handling", "wis"),
    ("arcana", "int"),
    ("athletics", "str"),
    ("deception", "cha"),
    ("history", "int"),
    ("insight", "wis"),
    ("intimidation", "cha"),
    ("investigation", "int"),
    ("medicine", "wis"),
    ("nature", "int"),
    ("perception", "wis"),
    ("performance", "cha"),
    ("persuasion", "cha"),
    ("religion", "int"),
    ("sleight-of-hand", "dex"),
    ("stealth", "dex"),
    ("survival", "wis"),
];

fn statistic(
    statistics: &mut RuntimeStatistics,
    reference: &EntryRef,
    key: &str,
    base: f64,
    unit: Option<&str>,
) {
    statistics.unverified_checks.remove(key);
    statistics.values.insert(
        key.into(),
        DerivedValue {
            base,
            value: base,
            unit: unit.map(str::to_owned),
            contributions: vec![Contribution {
                source: Some(reference.clone()),
                level: None,
                operation: ModifierOperation::Set,
                amount: base,
                description: "Profilo della forma".to_owned(),
                applied: true,
            }],
            override_value: None,
        },
    );
}

pub(in crate::platform) fn apply_statistics(
    statistics: &mut RuntimeStatistics,
    state: &Value,
) -> Result<()> {
    use grimoria_compendium::builder::{ProficiencyRank, QualifiedDefense};
    let Some(active) = Active::read(state.get("transformation"))? else {
        return Ok(());
    };
    let profile = &active.profile;
    let retain = &active.definition.retain;
    let reference = &active.form;
    if statistics.values.get("size").is_some_and(|stat| {
        stat.contributions
            .iter()
            .any(|entry| entry.source.as_ref() == Some(reference))
    }) {
        return Ok(());
    }
    let previous = std::mem::take(&mut statistics.proficiency_ranks);
    let character_proficiency = statistics
        .values
        .get("proficiency.bonus")
        .map(|stat| stat.value);
    let form_proficiency = (2.0 + ((profile.challenge - 1.0).max(0.0) / 4.0).floor()).min(9.0);
    statistic(
        statistics,
        reference,
        "proficiency.bonus",
        form_proficiency,
        None,
    );
    let mut modifiers = BTreeMap::new();
    for ability in ["str", "dex", "con", "int", "wis", "cha"] {
        let key = format!("ability.{ability}");
        let modifier_key = format!("{key}.modifier");
        let retained =
            retain.contains(&Retained::MentalAbilities) && matches!(ability, "int" | "wis" | "cha");
        let modifier = if retained {
            statistics.values.get(&modifier_key).map(|stat| stat.value)
        } else {
            let score = f64::from(
                *profile
                    .abilities
                    .get(ability)
                    .ok_or_else(Problem::internal)?,
            );
            let modifier = ((score - 10.0) / 2.0).floor();
            statistic(statistics, reference, &key, score, None);
            statistic(statistics, reference, &modifier_key, modifier, None);
            Some(modifier)
        };
        if let Some(modifier) = modifier {
            modifiers.insert(ability, modifier);
        }
    }
    let keep_proficiency = retain.contains(&Retained::SkillAndSaveProficiencies);
    for (key, ability, form_bonus) in modifiers
        .keys()
        .map(|ability| {
            (
                format!("saving-throw.{ability}"),
                *ability,
                profile
                    .saves
                    .iter()
                    .find(|save| save.name == *ability)
                    .map(|save| save.bonus),
            )
        })
        .chain(SKILLS.into_iter().map(|(skill, ability)| {
            (
                format!("skill.{skill}"),
                ability,
                profile
                    .skills
                    .iter()
                    .find(|row| row.name.to_ascii_lowercase().replace(' ', "-") == skill)
                    .map(|row| row.bonus),
            )
        }))
    {
        let Some(modifier) = modifiers.get(ability) else {
            continue;
        };
        let rank = if keep_proficiency {
            previous.get(&key).copied().unwrap_or(ProficiencyRank::None)
        } else {
            ProficiencyRank::None
        };
        let bonus = character_proficiency.unwrap_or_default();
        let base = modifier
            + match rank {
                ProficiencyRank::None => 0.0,
                ProficiencyRank::Half => (bonus / 2.0).floor(),
                ProficiencyRank::Proficient => bonus,
                ProficiencyRank::Expertise => 2.0 * bonus,
            };
        let value = form_bonus.map_or(base, |bonus| {
            if keep_proficiency {
                base.max(f64::from(bonus))
            } else {
                f64::from(bonus)
            }
        });
        statistic(statistics, reference, &key, value, None);
        statistics.proficiency_ranks.insert(
            key,
            if form_bonus.is_some() {
                rank.max(ProficiencyRank::Proficient)
            } else {
                rank
            },
        );
    }
    if let Some(dexterity) = modifiers.get("dex") {
        statistic(statistics, reference, "initiative", *dexterity, None);
    }
    if let Some(perception) = profile.passive_perception {
        statistic(
            statistics,
            reference,
            "perception.passive",
            f64::from(perception),
            None,
        );
    }
    let size = ["tiny", "small", "medium", "large", "huge", "gargantuan"]
        .iter()
        .position(|size| *size == profile.size)
        .ok_or_else(Problem::internal)?;
    statistic(
        statistics,
        reference,
        "size",
        size as f64,
        Some("size-category"),
    );
    statistic(
        statistics,
        reference,
        "armor.class",
        f64::from(profile.armor_class),
        None,
    );
    if active.original.is_some() {
        let points = effects::exhaustion::hit_points(state)?;
        statistic(
            statistics,
            reference,
            "hp.maximum",
            f64::from(points.maximum),
            None,
        );
    }
    statistics
        .values
        .retain(|key, _| !key.starts_with("movement."));
    for speed in &profile.movement {
        let feet = speed.feet.or_else(|| {
            profile
                .movement
                .iter()
                .find(|rate| Some(&rate.mode) == speed.equals.as_ref())?
                .feet
        });
        if let Some(feet) = feet {
            statistic(
                statistics,
                reference,
                &format!("movement.{}", speed.mode),
                feet,
                Some("feet"),
            );
        }
    }
    statistics.defenses = active
        .defenses()
        .into_iter()
        .map(|defense| QualifiedDefense {
            source: reference.clone(),
            defense,
        })
        .collect();
    Ok(())
}

pub(in crate::platform) fn reconcile_recovery(state: &mut Value) -> Result<()> {
    let Some(active) = Active::read(state.get("transformation"))? else {
        return Ok(());
    };
    if active.definition.hit_points == Health::FormTemporary && state["hitPoints"]["temporary"] == 0
    {
        remove_form_effect(&mut state["effects"], &active)?;
        reconcile_effects(state, false)?;
    }
    Ok(())
}
