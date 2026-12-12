use std::collections::{BTreeMap, BTreeSet};

use grimoria_compendium::{
    builder::EntryRef,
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
pub(in crate::platform) mod object;
pub(in crate::platform) mod reselection;
mod statistics;
pub(in crate::platform) use statistics::skill_ability;
mod suppression;
pub(in crate::platform) use statistics::apply_statistics;

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Health {
    FormWithOverflow,
    ObjectNoOverflow,
    FormTemporary,
    RetainedTemporary,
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
    Adapted,
}

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum TargetSave {
    FailedSave,
    WillingOrFailedSave,
    Willing,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum RecipientEnd {
    BonusAction,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum ConcentrationCompletion {
    UntilDispelled,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::platform) struct Definition {
    version: u8,
    hit_points: Health,
    retain: BTreeSet<Retained>,
    creature_type: Option<String>,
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
    recipient_end: Option<RecipientEnd>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    concentration_completion: Option<ConcentrationCompletion>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    ends_on_death: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    activation: Option<feature::Activation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    criteria: Option<reselection::Criteria>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reselection: Option<reselection::Rules>,
}

impl Definition {
    pub(in crate::platform) fn requires_save(&self) -> bool {
        matches!(
            self.target_save,
            Some(TargetSave::FailedSave | TargetSave::WillingOrFailedSave)
        )
    }

    pub(in crate::platform) fn permits_willing(&self) -> bool {
        matches!(
            self.target_save,
            Some(TargetSave::Willing | TargetSave::WillingOrFailedSave)
        )
    }

    pub(in crate::platform) fn requires_willing(&self) -> bool {
        self.target_save == Some(TargetSave::Willing)
    }

    pub(in crate::platform) fn requires_seen(&self) -> bool {
        self.criteria.as_ref().is_some_and(|criteria| criteria.seen)
    }

    pub(in crate::platform) fn reselection(&self) -> Option<reselection::Rules> {
        self.reselection
    }

    pub(in crate::platform) fn requires_shapechanger_attestation(&self) -> bool {
        self.excludes_shapechangers
    }

    pub(in crate::platform) fn offers_temporary_choice(&self) -> bool {
        matches!(
            self.hit_points,
            Health::FormTemporary | Health::RetainedTemporary | Health::LevelTemporary
        )
    }

    fn validate_worn(&self, worn: &BTreeSet<Uuid>) -> Result<()> {
        if self.equipment != Gear::Chosen && !worn.is_empty() {
            return Err(Problem::bad(
                "La fonte non consente di indossare equipaggiamento nella forma.",
            ));
        }
        Ok(())
    }

    pub(in crate::platform) fn gear_choices(&self) -> Option<&'static str> {
        match self.equipment {
            Gear::Chosen => Some("chosen"),
            Gear::Adapted => Some("adapted"),
            Gear::Melded | Gear::Retained => None,
        }
    }

    pub(in crate::platform) fn validate_gear_choices(&self, selected: &Selection) -> Result<()> {
        self.validate_worn(&selected.worn)?;
        if !selected.dropped.is_empty() && self.gear_choices().is_none() {
            return Err(Problem::bad(
                "La fonte non consente di lasciare cadere gli oggetti.",
            ));
        }
        Ok(())
    }

    pub(in crate::platform) async fn forms(
        &self,
        tx: &mut Tx<'_>,
        campaign: Uuid,
        challenge_limit: f64,
        search: &str,
        prohibited: &[String],
    ) -> Result<Value> {
        let rows = reselection::eligible(
            tx,
            campaign,
            self,
            Some(challenge_limit),
            search,
            prohibited,
            None,
        )
        .await?
        .into_iter()
        .map(|row| row.view())
        .collect::<Vec<_>>();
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
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    seen: bool,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(super) worn: BTreeSet<Uuid>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) dropped: Vec<super::inventory::shape::DropItem>,
}

impl Selection {
    pub(in crate::platform) fn selects_gear(&self) -> bool {
        !self.worn.is_empty() || !self.dropped.is_empty()
    }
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    temporary: Option<u32>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Active {
    effect_id: Uuid,
    form: EntryRef,
    release: Uuid,
    definition: Definition,
    profile: Profile,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    object: Option<object::Profile>,
    original: Option<Reserve>,
    owns_temporary: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    until_dispelled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    suspended: Option<suppression::Suspended>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    worn: BTreeSet<Uuid>,
}

impl Active {
    pub(super) fn ends_on_death(&self) -> bool {
        self.definition.ends_on_death
    }

    pub(super) fn bonus_exit(&self) -> bool {
        !self.suspended() && self.definition.recipient_end.is_some()
    }

    pub(super) fn belongs_to(&self, effect: Uuid) -> bool {
        self.effect_id == effect
    }

    pub(super) fn read(value: Option<&Value>) -> Result<Option<Self>> {
        value
            .map(|value| serde_json::from_value(value.clone()).map_err(|_| Problem::internal()))
            .transpose()
    }

    pub(super) fn effective(value: Option<&Value>) -> Result<Option<Self>> {
        Ok(Self::read(value)?.filter(|active| !active.suspended()))
    }

    pub(super) fn suspended(&self) -> bool {
        self.suspended.is_some()
    }

    fn temporary_exhausted(&self, points: HitPoints) -> bool {
        !self.suspended()
            && self.definition.hit_points == Health::FormTemporary
            && points.temporary == 0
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
            "equipment":if self.suspended() { Gear::Retained } else { self.definition.equipment },
            "blocksCasting":!self.suspended() && self.definition.blocks_casting,
            "blocksSpeech":!self.suspended() && self.definition.blocks_speech,
        });
        if self.suspended() {
            view["suppressed"] = json!(true);
        }
        if self.until_dispelled {
            view["untilDispelled"] = json!(true);
        }
        if let Some(object) = &self.object {
            view["object"] = json!(object);
        } else if visible {
            view["form"] = json!(self.form);
        }
        view
    }

    pub(super) fn object_original_points(&self) -> Option<HitPoints> {
        if self.object.is_none() || self.suspended() {
            return None;
        }
        let points = self.original?;
        Some(HitPoints {
            current: points.current,
            maximum: points.maximum,
            temporary: points.temporary.unwrap_or(0),
        })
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

pub(in crate::platform) fn bonus_exit(state: &Value) -> Result<Option<Uuid>> {
    Ok(Active::effective(state.get("transformation"))?
        .filter(Active::bonus_exit)
        .map(|form| form.effect_id))
}

pub(in crate::platform) fn melds_equipment(state: &Value) -> Result<bool> {
    Ok(Active::effective(state.get("transformation"))?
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
        Active::effective(state.get("transformation"))?.is_none_or(|active| {
            matches!(active.definition.equipment, Gear::Retained | Gear::Adapted)
                || active.definition.equipment == Gear::Chosen
                    && id.is_some_and(|id| active.worn.contains(&id))
        }),
    )
}

pub(in crate::platform) enum CastingForm {
    Ordinary,
    Prohibited,
    AcquiredBeast(EntryRef),
}

pub(in crate::platform) fn blocks_casting(state: &Value) -> Result<bool> {
    Ok(Active::effective(state.get("transformation"))?
        .is_some_and(|active| active.definition.blocks_casting))
}

pub(in crate::platform) fn casting_form(state: &Value) -> Result<CastingForm> {
    let Some(active) = Active::effective(state.get("transformation"))? else {
        return Ok(CastingForm::Ordinary);
    };
    if !active.definition.blocks_casting {
        return Ok(CastingForm::Ordinary);
    }
    if active.definition.activation.is_none()
        || active.definition.creature_type.as_deref() != Some("beast")
    {
        return Ok(CastingForm::Prohibited);
    }
    let effect = state["effects"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|effect| {
            effect["id"].as_str().and_then(|id| id.parse().ok()) == Some(active.effect_id)
        });
    Ok(effect
        .and_then(|effect| effect.get("reference"))
        .and_then(|reference| serde_json::from_value(reference.clone()).ok())
        .map_or(CastingForm::Prohibited, CastingForm::AcquiredBeast))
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
    definition: &Definition,
) -> Result<(Uuid, Profile, Value)> {
    let row = reselection::eligible(tx, campaign, definition, None, "", &[], Some(reference))
        .await?
        .pop()
        .ok_or_else(Problem::missing)?;
    let mut data = row.block.0;
    definition.project_ordinary_form(&mut data)?;
    let profile = serde_json::from_value(data.clone()).map_err(|_| {
        Problem::conflict("Il blocco della forma non contiene le statistiche richieste.")
    })?;
    Ok((row.release_id, profile, data))
}

fn begin_form(
    state: &mut Value,
    selected: &Selection,
    mut active: Active,
    challenge_limit: f64,
    temporary_grant: u32,
) -> Result<()> {
    let source = &active.definition;
    source.validate_seen(selected.seen)?;
    if source.version != 1 {
        return Err(Problem::internal());
    }
    source.validate_gear_choices(selected)?;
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
    if active.profile.challenge > source.challenge_limit(challenge_limit) {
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
            temporary: None,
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
        active.owns_temporary = replace
            && matches!(
                source.hit_points,
                Health::FormTemporary | Health::RetainedTemporary
            );
    }
    active.worn.clone_from(&selected.worn);
    state["transformation"] = json!(active);
    let effective = effects::exhaustion::hit_points(state)?;
    state["hitPoints"]["current"] = json!(effective.current);
    Ok(())
}

pub(super) async fn start(tx: &mut Tx<'_>, state: &mut Value, start: Start<'_>) -> Result<()> {
    let (release, profile, _) =
        load_form(tx, start.campaign, &start.selected.form, &start.definition).await?;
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
            object: None,
            original: None,
            owns_temporary: false,
            until_dispelled: false,
            suspended: None,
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
        if let Some(temporary) = original.temporary {
            state["hitPoints"]["temporary"] = json!(temporary);
        }
    }
    if active.owns_temporary {
        state["hitPoints"]["temporary"] = json!(0);
    }
    state
        .as_object_mut()
        .expect("sheet state")
        .remove("transformation");
}

pub(in crate::platform) fn stabilize(state: &mut Value, effect: Uuid) -> Result<bool> {
    let Some(mut active) = Active::read(state.get("transformation"))? else {
        return Ok(false);
    };
    if !active.belongs_to(effect) || active.definition.concentration_completion.is_none() {
        return Ok(false);
    }
    active.until_dispelled = true;
    state["transformation"] = json!(active);
    Ok(true)
}

pub(in crate::platform) fn end_on_death(state: &mut Value) -> Result<bool> {
    let Some(active) = Active::read(state.get("transformation"))? else {
        return Ok(false);
    };
    if !active.definition.ends_on_death {
        return Ok(false);
    }
    remove_form_effect(&mut state["effects"], &active)?;
    reconcile_effects(state, false)?;
    Ok(true)
}

pub(super) fn reconcile_effects(state: &mut Value, incapacitated: bool) -> Result<Option<Uuid>> {
    let Some(mut active) = Active::read(state.get("transformation"))? else {
        return Ok(None);
    };
    let id = active.effect_id.to_string();
    let knocks_out = incapacitated && active.definition.ends_on_incapacitated
        || active.definition.ends_on_unconscious && effects::is_unconscious(state)?;
    let rows = state["effects"]
        .as_array_mut()
        .ok_or_else(Problem::internal)?;
    if knocks_out {
        rows.retain(|row| row["id"] != id);
    }
    if let Some(effect) = rows.iter().find(|row| row["id"] == id) {
        let suppressed = effects::entry_suppressed(effect)?;
        active.set_suppressed(state, suppressed)?;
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
    if active.suspended() {
        let ends_at_zero = active.definition.hit_points == Health::FormWithOverflow
            || active.definition.hit_points == Health::ObjectNoOverflow
                && active.definition.excludes_zero_hp;
        let ended = ends_at_zero && resolution.after.current == 0
            || active.definition.ends_on_incapacitated
                && life.after_hit_points(resolution, critical).state
                    != grimoria_compendium::hit_points::life::State::Healthy;
        return Ok(HealthChange {
            ended,
            ..HealthChange::default()
        });
    }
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
        let overflow = if active.object.is_some() {
            0
        } else {
            resolution.excess_damage
        };
        let remaining = u64::from(current).saturating_sub(overflow) as u32;
        // The life transition sees only damage that reached the original body.
        let mut life_resolution = resolution.clone();
        life_resolution.before = HitPoints {
            current,
            maximum,
            temporary: original.temporary.unwrap_or(0),
        };
        life_resolution.after = HitPoints {
            current: remaining,
            maximum,
            temporary: original.temporary.unwrap_or(resolution.after.temporary),
        };
        life_resolution.total_damage = overflow;
        life_resolution.excess_damage = overflow.saturating_sub(u64::from(current));
        resolution.after = life_resolution.after;
        resolution.excess_damage = life_resolution.excess_damage;
        result.stored_maximum = Some(original.maximum);
        result.life_resolution = Some(life_resolution);
        result.ended = true;
    } else if active.temporary_exhausted(resolution.after)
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

pub(in crate::platform) fn reconcile_recovery(state: &mut Value) -> Result<()> {
    let Some(active) = Active::effective(state.get("transformation"))? else {
        return Ok(());
    };
    if active.definition.hit_points == Health::FormTemporary && state["hitPoints"]["temporary"] == 0
    {
        remove_form_effect(&mut state["effects"], &active)?;
        reconcile_effects(state, false)?;
    }
    Ok(())
}
