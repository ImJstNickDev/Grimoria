//! Resource availability pinned to a creature's stat block and encounter instance.
use super::{creature_action_results as physical, model::*, *};
use game::effects::combat::{Edit, Effects};
use grimoria_compendium::summons::PhaseSummon;
use std::collections::{BTreeMap, BTreeSet};

pub(in crate::platform) const TEMPORARY_DURATION: &str = "creatureActionTemporaryUntilStart";
pub(in crate::platform) const TEMPORARY_ORIGIN: &str = "creatureActionTemporaryOrigin";

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Section {
    Actions,
    BonusActions,
    Reactions,
    Traits,
}

impl Section {
    fn key(self) -> &'static str {
        match self {
            Self::Actions => "actions",
            Self::BonusActions => "bonusActions",
            Self::Reactions => "reactions",
            Self::Traits => "traits",
        }
    }

    fn pool(self) -> Option<&'static str> {
        match self {
            Self::Actions => Some("action"),
            Self::BonusActions => Some("bonusAction"),
            Self::Reactions => Some("reaction"),
            Self::Traits => None,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Recharge {
    id: String,
    section: Section,
    index: usize,
    minimum: Option<u8>,
    #[serde(default = "one")]
    maximum: u8,
    recovery: Option<Recovery>,
    requires_state: Option<String>,
    attestation: Option<Attestation>,
    physical_save: Option<physical::Save>,
    physical_web: Option<webs::Recipe>,
    moving_sphere: Option<creature_sphere::Effect>,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Attestation {
    Cast,
    FailedSave,
}

fn one() -> u8 {
    1
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Recovery {
    ShortRest,
    LongRest,
    ShortOrLongRest,
}

impl Recovery {
    fn accepts(self, rest: Rest) -> bool {
        matches!(
            (self, rest),
            (Self::ShortOrLongRest, _)
                | (Self::ShortRest, Rest::Short)
                | (Self::LongRest, Rest::Long)
        )
    }
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Rest {
    Short,
    Long,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CreatureState {
    id: String,
    label: String,
    #[serde(default)]
    restrained: bool,
    #[serde(default)]
    resists_all_damage: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PhaseRule {
    trait_index: usize,
    restored_hp: u32,
    #[serde(default)]
    recharge: Vec<String>,
    maximum_minutes: Option<u16>,
    recovery: Recovery,
    summon: Option<PhaseSummon>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "camelCase")]
enum LegendarySection {
    #[default]
    LegendaryActions,
    MythicActions,
}

impl LegendarySection {
    fn key(self) -> &'static str {
        match self {
            Self::LegendaryActions => "legendaryActions",
            Self::MythicActions => "mythicActions",
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LegendaryAction {
    id: String,
    index: usize,
    cost: u8,
    #[serde(default)]
    once_per_turn_cycle: bool,
    #[serde(default)]
    section: LegendarySection,
    requires_state: Option<String>,
    enter_state: Option<String>,
    leave_state: Option<String>,
    #[serde(default)]
    next_choices: Vec<String>,
    healing_roll: Option<HealingRoll>,
    temporary_hit_points: Option<u32>,
    physical_attack: Option<physical::Attack>,
    #[serde(default)]
    disrupt_grappled_concentration: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct HealingRoll {
    count: u16,
    sides: u16,
}

impl HealingRoll {
    fn contains(&self, total: u16) -> bool {
        (self.count..=self.count * self.sides).contains(&total)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Legendary {
    maximum: u8,
    lair_maximum: Option<u8>,
    actions: Vec<LegendaryAction>,
}

impl Legendary {
    fn maximum(&self, in_lair: bool) -> u8 {
        if in_lair {
            self.lair_maximum.unwrap_or(self.maximum)
        } else {
            self.maximum
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StandardAttack {
    id: String,
    range_feet: u16,
    attack: physical::Attack,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Profile {
    version: u8,
    #[serde(default)]
    physical_attacks: Vec<StandardAttack>,
    #[serde(default)]
    recharge: Vec<Recharge>,
    legendary: Option<Legendary>,
    #[serde(default)]
    states: Vec<CreatureState>,
    phase: Option<PhaseRule>,
    #[serde(default)]
    retaliations: Vec<retaliations::Recipe>,
    #[serde(default)]
    hit_reactions: Vec<hit_reactions::Recipe>,
    damage_reaction: Option<damage_reactions::Recipe>,
    grapple: Option<grapples::Rule>,
    lair_clairvoyance: Option<creature_focus::lair::Grant>,
    flaming_sphere: Option<creature_focus::grants::DirectGrant>,
}

fn label<'a>(block: &'a Value, section: &str, index: usize) -> Option<&'a str> {
    block[section][index]["name"]
        .as_str()
        .filter(|name| !name.trim().is_empty())
}

fn valid_id(id: &str) -> bool {
    id.len() <= 80
        && id.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && id
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

impl Profile {
    fn read(member: &Value) -> Result<Option<Self>> {
        let block = &member["statBlock"];
        let Some(value) = block.get("actionEconomy") else {
            return Ok(None);
        };
        let invalid = || {
            Problem::conflict("Le disponibilità della revisione della creatura non sono valide.")
        };
        let data: Self = serde_json::from_value(value.clone()).map_err(|_| invalid())?;
        let mut ids = BTreeSet::new();
        let mut indices = BTreeSet::new();
        let states: BTreeSet<_> = data.states.iter().map(|state| state.id.as_str()).collect();
        let valid = data.version == 1
            && (!data.recharge.is_empty()
                || !data.physical_attacks.is_empty()
                || data.legendary.is_some()
                || data.phase.is_some()
                || !data.retaliations.is_empty()
                || !data.hit_reactions.is_empty()
                || data.damage_reaction.is_some()
                || data.grapple.is_some())
            && data.grapple.is_none_or(|rule| rule.valid(block))
            && data
                .recharge
                .iter()
                .filter(|action| action.moving_sphere.is_some())
                .count()
                == usize::from(data.flaming_sphere.is_some())
            && data
                .flaming_sphere
                .as_ref()
                .is_none_or(creature_focus::grants::DirectGrant::valid)
            && data.lair_clairvoyance.as_ref().is_none_or(|grant| {
                grant.valid()
                    && data
                        .legendary
                        .as_ref()
                        .is_some_and(|rule| rule.lair_maximum.is_some())
            })
            && data.states.len() == states.len()
            && data.states.iter().all(|state| {
                valid_id(&state.id)
                    && !state.label.trim().is_empty()
                    && state.label.chars().count() <= 100
            })
            && data.physical_attacks.len() <= 256
            && data.physical_attacks.iter().all(|action| {
                valid_id(&action.id)
                    && ids.insert(&action.id)
                    && (1..=52800).contains(&action.range_feet)
                    && indices.insert((Section::Actions, action.attack.action_index))
                    && data
                        .grapple
                        .is_none_or(|rule| rule.attack().action_index != action.attack.action_index)
                    && action.attack.valid(block)
            })
            && data.recharge.iter().all(|action| {
                valid_id(&action.id)
                    && ids.insert(&action.id)
                    && (1..=20).contains(&action.maximum)
                    && action.minimum.is_some() != action.recovery.is_some()
                    && action
                        .minimum
                        .is_none_or(|minimum| (1..=6).contains(&minimum))
                    && action
                        .requires_state
                        .as_deref()
                        .is_none_or(|state| states.contains(state))
                    && action.index <= 255
                    && indices.insert((action.section, action.index))
                    && label(block, action.section.key(), action.index).is_some()
                    && action
                        .physical_save
                        .is_none_or(|save| save.valid(&block[action.section.key()][action.index]))
                    && action
                        .physical_web
                        .as_ref()
                        .is_none_or(|web| web.valid() && action.physical_save.is_none())
                    && action.moving_sphere.is_none_or(|sphere| {
                        action.section == Section::Actions
                            && matches!(action.attestation, Some(Attestation::Cast))
                            && action.recovery == Some(Recovery::LongRest)
                            && action.physical_save.is_none()
                            && action.physical_web.is_none()
                            && sphere.valid(&block["actions"][action.index])
                    })
            })
            && data.legendary.as_ref().is_none_or(|legendary| {
                let mut indices = BTreeSet::new();
                (1..=20).contains(&legendary.maximum)
                    && legendary
                        .lair_maximum
                        .is_none_or(|max| (legendary.maximum..=20).contains(&max))
                    && !legendary.actions.is_empty()
                    && legendary.actions.iter().all(|action| {
                        valid_id(&action.id)
                            && ids.insert(&action.id)
                            && (1..=legendary.maximum).contains(&action.cost)
                            && action.index <= 255
                            && indices.insert((action.section, action.index))
                            && label(block, action.section.key(), action.index).is_some()
                            && (action.section != LegendarySection::MythicActions
                                || data.phase.is_some())
                            && [
                                action.requires_state.as_deref(),
                                action.enter_state.as_deref(),
                                action.leave_state.as_deref(),
                            ]
                            .into_iter()
                            .flatten()
                            .all(|state| states.contains(state))
                            && action.healing_roll.as_ref().is_none_or(|roll| {
                                (1..=20).contains(&roll.count) && (2..=100).contains(&roll.sides)
                            })
                            && action
                                .temporary_hit_points
                                .is_none_or(|amount| (1..=1_000_000).contains(&amount))
                            && action
                                .physical_attack
                                .is_none_or(|attack| attack.valid(block))
                            && (!action.disrupt_grappled_concentration
                                || (data.grapple.is_some()
                                    && action.physical_attack.is_none()
                                    && physical::fixed_damage_view(
                                        &block[action.section.key()][action.index],
                                    )
                                    .is_some()))
                            && action.next_choices.iter().all(|choice| {
                                choice != &action.id
                                    && legendary.actions.iter().any(|other| other.id == *choice)
                            })
                    })
            })
            && data.hit_reactions.len() <= 32
            && data.hit_reactions.iter().all(|rule| {
                valid_id(&rule.id)
                    && ids.insert(&rule.id)
                    && indices.insert((Section::Reactions, rule.index))
                    && rule.valid(block)
            })
            && data.damage_reaction.as_ref().is_none_or(|rule| {
                valid_id(&rule.id)
                    && ids.insert(&rule.id)
                    && indices.insert((Section::Reactions, rule.index))
                    && rule.valid(block)
            })
            && data.retaliations.len() <= 32
            && data.retaliations.iter().all(|rule| {
                valid_id(&rule.id)
                    && ids.insert(&rule.id)
                    && rule.valid(block)
                    && label(block, rule.section.key(), rule.index).is_some()
                    && rule
                        .requires_state
                        .as_deref()
                        .is_none_or(|state| states.contains(state))
                    && rule.temporary_action.as_ref().is_none_or(|id| {
                        data.legendary.as_ref().is_some_and(|legendary| {
                            legendary.actions.iter().any(|action| {
                                action.id == *id
                                    && action.temporary_hit_points.is_some()
                                    && action.section.key() == rule.section.key()
                                    && action.index == rule.index
                            })
                        })
                    })
            })
            && data.phase.as_ref().is_none_or(|phase| {
                phase.restored_hp > 0
                    && phase.restored_hp <= 1_000_000
                    && phase
                        .maximum_minutes
                        .is_none_or(|minutes| (1..=1440).contains(&minutes))
                    && phase.trait_index <= 255
                    && label(block, "traits", phase.trait_index).is_some()
                    && phase.summon.as_ref().is_none_or(PhaseSummon::valid)
                    && phase
                        .recharge
                        .iter()
                        .all(|id| data.recharge.iter().any(|action| action.id == *id))
            });
        if !valid {
            return Err(invalid());
        }
        Ok(Some(data))
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct LegendaryWindow {
    pub id: Uuid,
    pub participant: Uuid,
    pub spent: BTreeSet<Uuid>,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
struct RechargeState {
    // Encounter JSON from the first edition of this profile used a boolean.
    #[serde(skip_serializing_if = "Option::is_none")]
    used: Option<bool>,
    spent: u8,
    used_visit: Option<i32>,
    rolled_visit: Option<i32>,
    last_roll: Option<u8>,
}

impl RechargeState {
    fn spent(&self) -> u8 {
        self.spent.max(u8::from(self.used.unwrap_or(false)))
    }

    fn set_spent(&mut self, spent: u8) {
        self.spent = spent;
        self.used = None;
    }
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
struct State {
    recharge: BTreeMap<String, RechargeState>,
    recharge_closed_visit: Option<i32>,
    legendary_spent: u8,
    legendary_repeated: BTreeSet<String>,
    in_lair: bool,
    active_states: BTreeSet<String>,
    state_effects: BTreeMap<String, Uuid>,
    next_legendary_choices: BTreeSet<String>,
    phase_used: bool,
    phase_active: bool,
    phase_minutes: u16,
    phase_summon_pending: bool,
}

impl State {
    fn read(member: &Value) -> Result<Self> {
        member.get("creatureActionState").map_or_else(
            || Ok(Self::default()),
            |value| serde_json::from_value(value.clone()).map_err(|_| Problem::internal()),
        )
    }

    fn store(&self, member: &mut Value) {
        member["creatureActionState"] = json!(self);
    }

    fn has_state(&self, required: Option<&str>) -> bool {
        required.is_none_or(|id| self.active_states.contains(id))
    }
}

pub(super) fn validate(member: &Value) -> Result<()> {
    Profile::read(member).map(|_| ())
}

pub(super) fn active_retaliations(member: &Value) -> Result<Vec<retaliations::Active>> {
    if member["dead"] == true || !suppression::present(member) {
        return Ok(Vec::new());
    }
    let Some(profile) = Profile::read(member)? else {
        return Ok(Vec::new());
    };
    let state = State::read(member)?;
    let block = &member["statBlock"];
    profile
        .retaliations
        .into_iter()
        .filter(|rule| {
            state.has_state(rule.requires_state.as_deref())
                && rule.temporary_action.as_ref().is_none_or(|id| {
                    member[TEMPORARY_ORIGIN].as_str() == Some(id)
                        && member["temporaryHp"].as_u64().unwrap_or_default() > 0
                })
        })
        .map(|recipe| {
            let title = label(block, recipe.section.key(), recipe.index)
                .ok_or_else(Problem::internal)?
                .to_owned();
            let damage = recipe.formula(block).ok_or_else(Problem::internal)?;
            Ok(retaliations::Active {
                recipe,
                title,
                damage,
            })
        })
        .collect()
}

pub(super) fn on_start(member: &mut Value) -> Result<()> {
    game::transformation::object::expire_sheltered_temporary(member)?;
    if member[TEMPORARY_DURATION] == true {
        member["temporaryHp"] = json!(0);
        clear_temporary_duration(member);
    }
    if member.get("creatureActionState").is_some() {
        let mut state = State::read(member)?;
        state.legendary_spent = 0;
        state.legendary_repeated.clear();
        state.store(member);
    }
    Ok(())
}

pub(in crate::platform) fn clear_temporary_duration(member: &mut Value) {
    if let Some(fields) = member.as_object_mut() {
        fields.remove(TEMPORARY_DURATION);
        fields.remove(TEMPORARY_ORIGIN);
    }
}

pub(super) fn on_return(member: &mut Value) -> Result<()> {
    if member.get("creatureActionState").is_some() {
        let mut state = State::read(member)?;
        state.recharge_closed_visit = None;
        state.legendary_spent = 0;
        state.legendary_repeated.clear();
        state.in_lair = false;
        for action in state.recharge.values_mut() {
            action.used_visit = None;
            action.rolled_visit = None;
        }
        state.store(member);
    }
    Ok(())
}

pub(super) fn close_recharge(member: &mut Value, visit: i32) -> Result<()> {
    if Profile::read(member)?.is_some_and(|profile| !profile.recharge.is_empty()) {
        let mut state = State::read(member)?;
        state.recharge_closed_visit = Some(visit);
        state.store(member);
    }
    Ok(())
}

fn dead(member: &Value) -> bool {
    member["dead"] == true || member["life"] == "dead"
}

fn can_record_recharge(member: &Value, rule: &Recharge) -> Result<bool> {
    if rule.section == Section::Traits {
        return Ok(!dead(member)
            && suppression::present(member)
            && member["hp"].as_i64().is_some_and(|hp| hp > 0));
    }
    can_act(member)
}

pub(super) fn damage_reaction(member: &Value) -> Result<Option<damage_reactions::Recipe>> {
    Ok(Profile::read(member)?.and_then(|profile| profile.damage_reaction))
}

pub(super) fn hit_reactions(member: &Value) -> Result<Vec<hit_reactions::Recipe>> {
    Ok(Profile::read(member)?
        .map(|profile| profile.hit_reactions)
        .unwrap_or_default())
}

pub(super) fn has_independent_attack(member: &Value) -> bool {
    Profile::read(member)
        .is_ok_and(|profile| profile.is_some_and(|profile| !profile.physical_attacks.is_empty()))
}

pub(super) fn can_act(member: &Value) -> Result<bool> {
    let tags = Effects::read(member.get("ruleEffects"))?.tags();
    Ok(!dead(member)
        && suppression::present(member)
        && member["hp"].as_i64().is_some_and(|hp| hp > 0)
        && !tags.no_actions)
}

pub(super) fn eligible_ends(enc: &Encounter) -> Result<Vec<Uuid>> {
    if !enc.active_visit() || enc.legendary_window.is_some() {
        return Ok(Vec::new());
    }
    let mut owners = Vec::new();
    for member in &enc.participants {
        if let Some(id) = uid(member, "id")
            && let Some(profile) = Profile::read(member)?
            && let Some(legendary) = profile.legendary
            && !dead(member)
        {
            let state = State::read(member)?;
            // Conditions can end at this boundary. Re-evaluate the owner's ability to act when spending.
            if legendary
                .actions
                .iter()
                .any(|action| legendary_allowed(&legendary, action, &state))
            {
                owners.push(id);
                if owners.len() == 2 {
                    break;
                }
            }
        }
    }
    Ok(enc
        .turn_members
        .iter()
        .copied()
        .filter(|id| {
            enc.is_acting(*id)
                && enc.participant(*id).is_ok()
                && owners.iter().any(|owner| owner != id)
        })
        .collect())
}

fn legendary_allowed(legendary: &Legendary, action: &LegendaryAction, state: &State) -> bool {
    action.cost
        <= legendary
            .maximum(state.in_lair)
            .saturating_sub(state.legendary_spent)
        && (!action.once_per_turn_cycle || !state.legendary_repeated.contains(&action.id))
        && (action.section != LegendarySection::MythicActions || state.phase_active)
        && state.has_state(action.requires_state.as_deref())
        && (state.next_legendary_choices.is_empty()
            || state.next_legendary_choices.contains(&action.id))
}

fn can_roll(
    enc: &Encounter,
    member: &Value,
    state: &State,
    definition: &Recharge,
    action: &RechargeState,
) -> bool {
    enc.active_visit()
        && enc.legendary_window.is_none()
        && uid(member, "id").is_some_and(|id| enc.is_acting(id))
        && !dead(member)
        && suppression::present(member)
        && definition.minimum.is_some()
        && action.spent() > 0
        && action.used_visit != Some(enc.frontier)
        && action.rolled_visit != Some(enc.frontier)
        && state.recharge_closed_visit != Some(enc.frontier)
}

fn legendary_window(enc: &Encounter, participant: Uuid) -> Option<&LegendaryWindow> {
    enc.legendary_window.as_ref().filter(|w| {
        enc.active_visit() && w.participant != participant && !w.spent.contains(&participant)
    })
}

pub(super) fn physical_save_of(member: &Value, id: &str) -> Result<Option<physical::Save>> {
    Ok(Profile::read(member)?
        .and_then(|profile| profile.recharge.into_iter().find(|action| action.id == id))
        .and_then(|action| action.physical_save))
}

pub(super) fn view(enc: &Encounter, member: &Value, economy: &Value) -> Result<Option<Value>> {
    let Some(profile) = Profile::read(member)? else {
        return Ok(None);
    };
    let state = State::read(member)?;
    let participant = required(member, "id")?;
    let ready = can_act(member)?;
    let block = &member["statBlock"];
    let unused = RechargeState::default();
    let active = enc.active_visit();
    let standard_action = active
        && enc.is_acting(participant)
        && enc.legendary_window.is_none()
        && ready
        && economy["pools"].as_array().is_some_and(|pools| {
            pools
                .iter()
                .any(|pool| pool["id"] == "action" && pool["available"] == true)
        });
    let physical_attacks: Vec<_> = profile
        .physical_attacks
        .iter()
        .map(|action| {
            json!({"id":action.id,"rangeFeet":action.range_feet,
            "rule":action.attack.view(block),"canUse":standard_action})
        })
        .collect();
    let recharge: Vec<_> = profile.recharge.iter().map(|action| -> Result<_> {
        let row = state.recharge.get(&action.id).unwrap_or(&unused);
        let has_payment = action.section.pool().is_none_or(|pool| {
            economy["pools"].as_array().is_some_and(|pools| pools.iter().any(|p| {
                p["id"] == pool && p["available"] == true
            }))
        });
        let remaining = action.maximum.saturating_sub(row.spent());
        let mut view = json!({"id":action.id,"name":label(block,action.section.key(),action.index),"minimum":action.minimum,
            "maximum":action.maximum,"remaining":remaining,"recovery":action.recovery,"attestation":action.attestation,
            "physicalSave":action.physical_save.map(|save| save.view(&block[action.section.key()][action.index])),
            "physicalWeb":action.physical_web,
            "ready":remaining>0,"lastRoll":row.last_roll,"canRoll":can_roll(enc,member,&state,action,row),
            "canUse":active && can_record_recharge(member,action)? && remaining>0 && has_payment
                && (action.moving_sphere.is_none() || enc.is_acting(participant) && enc.legendary_window.is_none())
                && state.has_state(action.requires_state.as_deref())});
        if let Some(sphere) = action.moving_sphere {
            view["spherePlacementRangeFeet"] = json!(sphere.placement_range_feet);
        }
        Ok(view)
    }).collect::<Result<_>>()?;
    let retaliation_needs_distance = profile
        .retaliations
        .iter()
        .any(|rule| rule.needs_distance());
    let has_retaliation = !profile.retaliations.is_empty();
    let legendary = profile.legendary.map(|legendary| {
        let maximum = legendary.maximum(state.in_lair);
        let window = legendary_window(enc, participant);
        let actions: Vec<_> = legendary.actions.iter().map(|action| {
            json!({"id":action.id,"name":label(block,action.section.key(),action.index),"cost":action.cost,
                "mythic":action.section==LegendarySection::MythicActions,"healingRoll":action.healing_roll,
                "requiresRayTarget":action.section.key()=="legendaryActions" && super::creature_cones::legendary_requires_target(member,action.index),
                "temporaryHitPoints":action.temporary_hit_points,
                "physicalAttack":action.physical_attack.map(|attack| attack.view(block)),
                "grapple":profile.grapple.filter(|rule| action.physical_attack.is_some_and(|attack| attack.action_index == rule.attack().action_index)).map(|rule| rule.view(block)),
                "disruptGrappledConcentration":action.disrupt_grappled_concentration.then(|| physical::fixed_damage_view(&block[action.section.key()][action.index])).flatten(),
                "usedThisCycle":state.legendary_repeated.contains(&action.id),
                "canUse":window.is_some() && ready && legendary_allowed(&legendary,action,&state)})
        }).collect();
        let spent_window = enc.legendary_window.as_ref().filter(|w| active && w.spent.contains(&participant));
        json!({"maximum":maximum,"remaining":maximum.saturating_sub(state.legendary_spent),
            "hasLair":legendary.lair_maximum.is_some(),"inLair":state.in_lair,
            "windowId":window.map(|w| w.id),"spentWindowId":spent_window.map(|w|w.id),"actions":actions})
    });
    let states: Vec<_> = profile.states.iter().map(|rule| {
        json!({"id":rule.id,"label":rule.label,"active":state.active_states.contains(&rule.id)})
    }).collect();
    let phase = profile.phase.map(|rule| {
        let summon = rule
            .summon
            .filter(|_| state.phase_summon_pending)
            .map(|summon| {
                json!({"rangeFeet":summon.range_feet,
                "names":summon.variants.into_iter().map(|variant|variant.name).collect::<Vec<_>>()})
            });
        json!({"name":label(block,"traits",rule.trait_index),
        "active":state.phase_active,"used":state.phase_used,"elapsedMinutes":state.phase_minutes,
        "maximumMinutes":rule.maximum_minutes,"recovery":rule.recovery,"summon":summon})
    });
    let damage_reaction = profile
        .damage_reaction
        .as_ref()
        .map(|rule| damage_reactions::view(enc, member, rule, economy))
        .transpose()?;
    let retaliation = active_retaliations(member)?;
    let mut result = json!({"visit":active.then_some(enc.frontier),"recharge":recharge,"legendary":legendary,
    "lairClairvoyance":profile.lair_clairvoyance.is_some() && state.in_lair && ready,
    "states":states,"phase":phase,
    "canAttestContact":active && retaliation.iter().any(|rule|rule.recipe.takes_contact()),
    "contactNeedsDistance":retaliation.iter().any(|rule|rule.recipe.takes_contact() && rule.recipe.needs_distance()),
    "retaliationNeedsDistance":retaliation_needs_distance,
    "retaliationCanUseMeleeHit":has_retaliation,"damageReaction":damage_reaction,
    "grapple":profile.grapple.map(|rule| {
        let mut view = rule.view(block);
        view["canUse"] = json!(standard_action);
        view
    })});
    if !physical_attacks.is_empty() {
        result["physicalAttacks"] = json!(physical_attacks);
    }
    Ok(Some(result))
}

#[derive(Deserialize)]
#[serde(
    tag = "operation",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Input {
    UsePhysicalAttack {
        action_id: String,
        visit: i32,
        distance_feet: u16,
        expected_help_id: Option<Uuid>,
        physical_attack: physical::PhysicalAttack,
    },
    UseRecharge {
        action_id: String,
        visit: i32,
        #[serde(default)]
        confirmed: bool,
        physical_save: Option<physical::PhysicalSave>,
        physical_web: Option<webs::WebAttack>,
        concentration: Option<creature_focus::ActionFocus>,
        sphere_placement: Option<creature_sphere::Placement>,
    },
    RollRecharge {
        action_id: String,
        visit: i32,
        face: u8,
    },
    AttestLairConcentration {
        attestation: creature_focus::lair::Attestation,
    },
    SetLairConcentrationSense {
        concentration_id: Uuid,
        sense: creature_focus::lair::Sense,
    },
    UseGrappleAttack {
        visit: i32,
        physical_attack: physical::PhysicalAttack,
        grapple_placement: grapples::Placement,
    },
    UseLegendary {
        action_id: String,
        window_id: Uuid,
        healing_total: Option<u16>,
        #[serde(default)]
        replace_temporary: bool,
        physical_attack: Option<physical::PhysicalAttack>,
        concentration: Option<creature_focus::ActionFocus>,
        concentration_disruption: Option<physical::PhysicalDamage>,
        grapple_placement: Option<grapples::Placement>,
        ray_target: Option<Uuid>,
    },
    CorrectRecharge {
        action_id: String,
        ready: Option<bool>,
        remaining: Option<u8>,
        reason: String,
    },
    AttestState {
        state_id: String,
        active: bool,
        reason: String,
    },
    Recover {
        rest: Rest,
    },
    RecordPhaseTime {
        elapsed_minutes: u16,
    },
    CorrectLegendary {
        remaining: u8,
        reason: String,
        unlock_action_id: Option<String>,
        reopen_window_id: Option<Uuid>,
    },
    SetLair {
        in_lair: bool,
        reason: String,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CommandPayload {
    participant_id: Uuid,
    #[serde(flatten)]
    input: Input,
}

fn unavailable() -> Problem {
    Problem::conflict("L’uso non è disponibile in questa finestra del turno.")
}

pub(super) async fn apply(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    stored: &mut Stored,
    payload: Value,
) -> Result<Value> {
    let CommandPayload {
        participant_id,
        input,
    } = decode(payload)?;
    let index = stored
        .enc
        .participants
        .iter()
        .position(|p| uid(p, "id") == Some(participant_id))
        .ok_or_else(Problem::missing)?;
    let member = &stored.enc.participants[index];
    let profile = Profile::read(member)?.ok_or_else(Problem::missing)?;
    let mut state = State::read(member)?;
    let context = stored.context(scope);
    let detail = match input {
        Input::UsePhysicalAttack {
            action_id,
            visit,
            distance_feet,
            expected_help_id,
            mut physical_attack,
        } => {
            let rule = profile
                .physical_attacks
                .iter()
                .find(|rule| rule.id == action_id)
                .ok_or_else(Problem::missing)?;
            if !scope.actor.is_dm
                || !stored.enc.active_visit()
                || !stored.is_acting(participant_id)
                || stored.enc.legendary_window.is_some()
                || stored.enc.frontier != visit
                || !can_act(member)?
            {
                return Err(unavailable());
            }
            if distance_feet > rule.range_feet {
                return Err(Problem::conflict(
                    "Il bersaglio è oltre la portata dell’attacco.",
                ));
            }
            let target = physical_attack.target_participant_id;
            let received = help::for_creature_attack(stored, participant_id, target);
            if received.first().copied() != expected_help_id {
                return Err(help::stale());
            }
            physical_attack.help_advantage = expected_help_id.is_some();
            physical_attack.within_five_feet = Some(distance_feet <= 5);
            rules::payment(
                tx,
                &context,
                &mut stored.enc.participants[index],
                "action",
                None,
                true,
                rules::PaymentPurpose::Attack,
            )
            .await?;
            let result = physical::attack(
                tx,
                &context,
                stored,
                participant_id,
                &action_id,
                rule.attack,
                physical_attack,
            )
            .await?;
            help::consume_creature_roll(
                tx,
                scope,
                stored,
                &received,
                json!({"participantId":participant_id,"targetId":target,"resultId":result["resultId"]}),
            )
            .await?;
            state.recharge_closed_visit = Some(visit);
            let mut detail = json!({"operation":"usePhysicalAttack","actionId":action_id,
                "visit":visit,"distanceFeet":distance_feet,"physicalAttack":result,"_dmDetails":true});
            if let Some(id) = expected_help_id {
                detail["helpId"] = json!(id);
            }
            detail
        }
        Input::AttestLairConcentration { attestation } => {
            let grant = profile
                .lair_clairvoyance
                .as_ref()
                .ok_or_else(Problem::missing)?;
            if !state.in_lair {
                return Err(Problem::conflict(
                    "La creatura deve trovarsi nella sua tana per questo lancio.",
                ));
            }
            let mut value = creature_focus::lair::attest(
                tx,
                &context,
                &mut stored.enc.participants,
                participant_id,
                grant,
                attestation,
            )
            .await?;
            value["operation"] = json!("attestLairConcentration");
            value
        }
        Input::SetLairConcentrationSense {
            concentration_id,
            sense,
        } => {
            let mut value = creature_focus::lair::set_sense(
                tx,
                &context,
                &mut stored.enc.participants[index],
                concentration_id,
                sense,
            )
            .await?;
            value["operation"] = json!("setLairConcentrationSense");
            value
        }
        Input::UseGrappleAttack {
            visit,
            physical_attack,
            grapple_placement,
        } => {
            let rule = profile.grapple.ok_or_else(Problem::missing)?;
            if !scope.actor.is_dm
                || !stored.enc.active_visit()
                || !stored.enc.is_acting(participant_id)
                || stored.enc.legendary_window.is_some()
                || stored.enc.frontier != visit
                || !can_act(member)?
            {
                return Err(unavailable());
            }
            rules::payment(
                tx,
                &context,
                &mut stored.enc.participants[index],
                "action",
                None,
                true,
                rules::PaymentPurpose::Attack,
            )
            .await?;
            let result = grapples::attack(
                tx,
                &context,
                stored,
                participant_id,
                "grapple-attack",
                rule,
                physical_attack,
                grapple_placement,
            )
            .await?;
            state.recharge_closed_visit = Some(visit);
            json!({"operation":"useGrappleAttack","visit":visit,"physicalAttack":result,"_dmDetails":true})
        }
        Input::UseRecharge {
            action_id,
            visit,
            confirmed,
            physical_save,
            physical_web,
            concentration,
            sphere_placement,
        } => {
            let action = profile
                .recharge
                .iter()
                .find(|action| action.id == action_id)
                .ok_or_else(Problem::missing)?;
            let permitted = state.has_state(action.requires_state.as_deref());
            let entry = state.recharge.entry(action_id.clone()).or_default();
            let before = action.maximum.saturating_sub(entry.spent());
            if !stored.enc.active_visit()
                || stored.enc.frontier != visit
                || before == 0
                || !permitted
                || (action.attestation.is_some() && !confirmed)
                || (action.moving_sphere.is_some()
                    && (!stored.enc.is_acting(participant_id)
                        || stored.enc.legendary_window.is_some()))
                || !can_record_recharge(member, action)?
            {
                return Err(unavailable());
            }
            let name =
                label(&member["statBlock"], action.section.key(), action.index).map(str::to_owned);
            let sphere_cast = match (action.moving_sphere, sphere_placement) {
                (Some(effect), Some(placement))
                    if physical_save.is_none()
                        && physical_web.is_none()
                        && concentration.is_none() =>
                {
                    use creature_focus::grants::{self, GrantKind};
                    let spell = grants::resolve(
                        tx,
                        &context,
                        member,
                        GrantKind::FlamingSphere,
                        Some(&action_id),
                    )
                    .await?;
                    if spell.data["level"] != 2
                        || spell.data["range"]["kind"] != "distance"
                        || spell.data["range"]["feet"].as_u64()
                            != Some(u64::from(effect.placement_range_feet))
                    {
                        return Err(Problem::conflict(
                            "La portata del lancio non coincide con la fonte.",
                        ));
                    }
                    placement.verify(effect.placement_range_feet)?;
                    let definition = member["statBlock"]["actions"][action.index].clone();
                    Some((effect, placement, spell, definition))
                }
                (None, None) => None,
                _ => return Err(Problem::bad("Registra la posizione iniziale della sfera.")),
            };
            if concentration.is_some() && matches!(action.attestation, Some(Attestation::Cast)) {
                return Err(Problem::bad(
                    "Dichiara la concentrazione dalla fonte dell’incantesimo.",
                ));
            }
            let concentration = concentration
                .map(|focus| {
                    Ok::<_, Problem>((
                        focus,
                        creature_focus::RecordedAction::new(member, &action_id, &context)?,
                    ))
                })
                .transpose()?;
            let saves = match (action.physical_save, physical_save) {
                (Some(definition), Some(roll)) => {
                    let profile = member["statBlock"][action.section.key()][action.index].clone();
                    Some(
                        physical::saving_throws(
                            tx,
                            &context,
                            stored,
                            physical::SaveSource {
                                participant: participant_id,
                                action_id: &action_id,
                                action: &profile,
                                definition,
                                origin: super::physical_save_dice::Origin::Action {
                                    source: participant_id,
                                    action_id: &action_id,
                                },
                            },
                            roll,
                        )
                        .await?,
                    )
                }
                (None, None) => None,
                _ => {
                    return Err(Problem::bad(
                        "Controlla i tiri salvezza fisici della capacità.",
                    ));
                }
            };
            let own_turn = stored.enc.is_acting(participant_id);
            if let Some(pool) = action.section.pool().filter(|_| sphere_cast.is_none()) {
                rules::payment(
                    tx,
                    &context,
                    &mut stored.enc.participants[index],
                    pool,
                    None,
                    true,
                    rules::PaymentPurpose::Ability,
                )
                .await?;
            }
            let web = match (&action.physical_web, physical_web) {
                (Some(definition), Some(roll)) => Some(
                    webs::attack(
                        tx,
                        &context,
                        stored,
                        participant_id,
                        definition.clone(),
                        roll,
                    )
                    .await?,
                ),
                (None, None) => None,
                _ => return Err(Problem::bad("Controlla l’attacco fisico della ragnatela.")),
            };
            entry.set_spent(action.maximum - before + 1);
            entry.used_visit = Some(visit);
            if own_turn {
                state.recharge_closed_visit = Some(visit);
            }
            let mut detail = json!({"operation":"useRecharge","actionId":action_id,"actionName":name,"visit":visit,"before":before,"after":before-1,"physicalSave":saves,"physicalWeb":web});
            if let Some((effect, placement, spell, definition)) = sphere_cast {
                let identity = creature_focus::grants::begin(
                    tx,
                    &context,
                    &mut stored.enc.participants,
                    participant_id,
                    spell,
                    placement.expected_concentration_id,
                    placement.confirm_replacement,
                )
                .await?;
                creature_sphere::place(
                    &mut stored.enc.participants[index],
                    context.encounter,
                    identity.concentration_id,
                    action_id,
                    definition,
                    effect,
                    placement,
                )?;
                detail["concentrationId"] = json!(identity.concentration_id);
            }
            if let Some((concentration, recorded_action)) = concentration {
                detail["concentrationId"] = json!(
                    concentration
                        .begin(
                            tx,
                            &context,
                            &mut stored.enc.participants,
                            participant_id,
                            recorded_action,
                            name.as_deref().ok_or_else(Problem::internal)?
                        )
                        .await?
                );
            }
            detail
        }
        Input::RollRecharge {
            action_id,
            visit,
            face,
        } => {
            let action = profile
                .recharge
                .iter()
                .find(|action| action.id == action_id)
                .ok_or_else(Problem::missing)?;
            let minimum = action.minimum.ok_or_else(unavailable)?;
            if !(1..=6).contains(&face) {
                return Err(Problem::bad(
                    "Inserisci il risultato fisico del d6, da 1 a 6.",
                ));
            }
            if stored.enc.frontier != visit
                || !state
                    .recharge
                    .get(&action_id)
                    .is_some_and(|entry| can_roll(&stored.enc, member, &state, action, entry))
            {
                return Err(unavailable());
            }
            let entry = state.recharge.entry(action_id.clone()).or_default();
            let before = action.maximum.saturating_sub(entry.spent());
            if face >= minimum {
                entry.set_spent(0);
            }
            entry.rolled_visit = Some(visit);
            entry.last_roll = Some(face);
            json!({"operation":"rollRecharge","actionId":action_id,"actionName":label(&member["statBlock"],action.section.key(),action.index),
                "visit":visit,"face":face,"minimum":minimum,"before":before,"after":action.maximum.saturating_sub(entry.spent()),"recharged":face>=minimum})
        }
        Input::UseLegendary {
            action_id,
            window_id,
            healing_total,
            replace_temporary,
            physical_attack,
            concentration,
            concentration_disruption,
            grapple_placement,
            ray_target,
        } => {
            let legendary = profile.legendary.as_ref().ok_or_else(Problem::missing)?;
            let action = legendary
                .actions
                .iter()
                .find(|action| action.id == action_id)
                .ok_or_else(Problem::missing)?;
            let window = legendary_window(&stored.enc, participant_id)
                .filter(|window| window.id == window_id)
                .ok_or_else(unavailable)?;
            if !can_act(member)? || !legendary_allowed(legendary, action, &state) {
                return Err(unavailable());
            }
            let requires_ray_target = action.section.key() == "legendaryActions"
                && super::creature_cones::legendary_requires_target(member, action.index);
            match (requires_ray_target, ray_target) {
                (true, Some(target)) => {
                    super::creature_cones::check_rays(tx, stored, participant_id, &[target])
                        .await?;
                }
                (false, None) => {}
                _ => return Err(Problem::bad("Controlla il destinatario dei raggi.")),
            }
            let maximum = legendary.maximum(state.in_lair);
            let before = maximum.saturating_sub(state.legendary_spent);
            state.legendary_spent += action.cost;
            if action.once_per_turn_cycle {
                state.legendary_repeated.insert(action_id.clone());
            }
            let after_participant = window.participant;
            let action_name =
                label(&member["statBlock"], action.section.key(), action.index).map(str::to_owned);
            let concentration = concentration
                .map(|focus| {
                    Ok::<_, Problem>((
                        focus,
                        creature_focus::RecordedAction::new(member, &action_id, &context)?,
                    ))
                })
                .transpose()?;
            let member = &mut stored.enc.participants[index];
            let healing = match (&action.healing_roll, healing_total) {
                (Some(roll), Some(total)) if roll.contains(total) => {
                    Some(rules::heal_creature(member, total)?)
                }
                (None, None) => None,
                _ => return Err(Problem::bad("Controlla il totale fisico della guarigione.")),
            };
            let temporary_hit_points = match action.temporary_hit_points {
                Some(amount) => {
                    let takes_award =
                        replace_temporary || member["temporaryHp"].as_u64().unwrap_or(0) == 0;
                    let change =
                        rules::grant_creature_temporary(member, amount, replace_temporary)?;
                    if takes_award {
                        member[TEMPORARY_DURATION] = json!(true);
                        member[TEMPORARY_ORIGIN] = json!(&action_id);
                    }
                    Some(change)
                }
                None if replace_temporary => {
                    return Err(Problem::bad("La scelta non assegna PF temporanei."));
                }
                None => None,
            };
            for (id, enabled) in [
                (action.enter_state.as_ref(), true),
                (action.leave_state.as_ref(), false),
            ] {
                if let Some(id) = id {
                    let definition = profile
                        .states
                        .iter()
                        .find(|state| state.id == *id)
                        .ok_or_else(Problem::internal)?;
                    set_state(
                        member,
                        &mut state,
                        definition,
                        enabled,
                        context.encounter,
                        participant_id,
                    )?;
                }
            }
            state.next_legendary_choices = action.next_choices.iter().cloned().collect();
            let grapple = profile.grapple.filter(|rule| {
                action
                    .physical_attack
                    .is_some_and(|attack| attack.action_index == rule.attack().action_index)
            });
            let attack = match (
                action.physical_attack,
                physical_attack,
                grapple,
                grapple_placement,
            ) {
                (Some(_), Some(roll), Some(rule), Some(placement)) => Some(
                    grapples::attack(
                        tx,
                        &context,
                        stored,
                        participant_id,
                        &action_id,
                        rule,
                        roll,
                        placement,
                    )
                    .await?,
                ),
                (Some(definition), Some(roll), None, None) => Some(
                    physical::attack(
                        tx,
                        &context,
                        stored,
                        participant_id,
                        &action_id,
                        definition,
                        roll,
                    )
                    .await?,
                ),
                (None, None, None, None) => None,
                _ => return Err(Problem::bad("Controlla l’attacco fisico della scelta.")),
            };
            let disruption = match (
                action.disrupt_grappled_concentration,
                concentration_disruption,
            ) {
                (true, Some(roll)) if concentration.is_none() => {
                    let target_id = roll.target_participant_id;
                    let target = stored.enc.participant(target_id)?;
                    let source = &stored.enc.participants[index];
                    if !grapples::held_by(tx, &context, target, source).await? {
                        return Err(Problem::conflict(
                            "Seleziona un bersaglio afferrato da questa creatura.",
                        ));
                    }
                    let mut result = physical::fixed_damage(
                        tx,
                        &context,
                        participant_id,
                        target,
                        &action_id,
                        &source["statBlock"][action.section.key()][action.index],
                        roll,
                    )
                    .await?;
                    result["endedConcentrationId"] = json!(
                        creature_focus::disrupt(
                            tx,
                            &context,
                            &mut stored.enc.participants,
                            target_id
                        )
                        .await?
                    );
                    stored.reconcile(tx, scope.campaign, true).await?;
                    Some(result)
                }
                (false, None) => None,
                _ => {
                    return Err(Problem::bad(
                        "Registra il bersaglio e il danno fisico della capacità.",
                    ));
                }
            };
            let mut detail = json!({"operation":"useLegendary","actionId":action_id,
                "actionName":action_name,
                "windowId":window_id,"afterParticipantId":after_participant,"visit":stored.enc.frontier,
                "amount":action.cost,"before":before,"after":maximum-state.legendary_spent,
                "healing":healing,"temporaryHitPoints":temporary_hit_points,"physicalAttack":attack});
            if let Some(disruption) = disruption {
                detail["concentrationDisruption"] = disruption;
                detail["_dmDetails"] = json!(true);
            }
            if let Some((concentration, recorded_action)) = concentration {
                detail["concentrationId"] = json!(
                    concentration
                        .begin(
                            tx,
                            &context,
                            &mut stored.enc.participants,
                            participant_id,
                            recorded_action,
                            action_name.as_deref().ok_or_else(Problem::internal)?
                        )
                        .await?
                );
            }
            stored
                .enc
                .legendary_window
                .as_mut()
                .ok_or_else(Problem::internal)?
                .spent
                .insert(participant_id);
            detail
        }
        Input::CorrectRecharge {
            action_id,
            ready,
            remaining,
            reason,
        } => {
            let action = profile
                .recharge
                .iter()
                .find(|action| action.id == action_id)
                .ok_or_else(Problem::missing)?;
            let reason = correction_reason(&reason)?;
            let entry = state.recharge.entry(action_id.clone()).or_default();
            let before = action.maximum.saturating_sub(entry.spent());
            let after = match (ready, remaining) {
                (Some(ready), None) => {
                    if ready {
                        action.maximum
                    } else {
                        0
                    }
                }
                (None, Some(remaining)) if remaining <= action.maximum => remaining,
                _ => return Err(Problem::bad("Controlla il saldo della ricarica.")),
            };
            entry.set_spent(action.maximum - after);
            if after < before && stored.enc.active_visit() {
                entry.used_visit = Some(stored.enc.frontier);
            }
            json!({"operation":"correctRecharge","actionId":action_id,
                "actionName":label(&member["statBlock"],action.section.key(),action.index),"reason":reason,"before":before,"after":after})
        }
        Input::AttestState {
            state_id,
            active,
            reason,
        } => {
            let definition = profile
                .states
                .iter()
                .find(|state| state.id == state_id)
                .ok_or_else(Problem::missing)?;
            let reason = correction_reason(&reason)?;
            let before = state.active_states.contains(&state_id);
            set_state(
                &mut stored.enc.participants[index],
                &mut state,
                definition,
                active,
                context.encounter,
                participant_id,
            )?;
            if !active {
                if let Some(legendary) = &profile.legendary {
                    state.next_legendary_choices.retain(|id| {
                        legendary.actions.iter().any(|action| {
                            action.id == *id && action.requires_state.as_deref() != Some(&state_id)
                        })
                    });
                }
            }
            json!({"operation":"attestState","state":definition.label,"reason":reason,"before":before,"after":active})
        }
        Input::Recover { rest } => {
            let mut recovered = Vec::new();
            for action in &profile.recharge {
                if action.recovery.is_some_and(|rule| rule.accepts(rest))
                    && let Some(entry) = state.recharge.get_mut(&action.id)
                    && entry.spent() > 0
                {
                    entry.set_spent(0);
                    recovered.push(&action.id);
                }
            }
            let phase_recovered = profile
                .phase
                .as_ref()
                .is_some_and(|phase| phase.recovery.accepts(rest))
                && state.phase_used;
            if phase_recovered {
                state.phase_used = false;
                state.phase_active = false;
                state.phase_minutes = 0;
                state.phase_summon_pending = false;
            }
            if recovered.is_empty() && !phase_recovered {
                return Err(unavailable());
            }
            json!({"operation":"recover","rest":rest,"recovered":recovered,"phaseRecovered":phase_recovered})
        }
        Input::RecordPhaseTime { elapsed_minutes } => {
            let maximum = profile
                .phase
                .as_ref()
                .and_then(|phase| phase.maximum_minutes)
                .ok_or_else(Problem::missing)?;
            if !state.phase_active || elapsed_minutes <= state.phase_minutes {
                return Err(unavailable());
            }
            let before = state.phase_minutes;
            state.phase_minutes = elapsed_minutes.min(maximum);
            state.phase_active = elapsed_minutes < maximum;
            json!({"operation":"recordPhaseTime","before":before,"after":state.phase_minutes,"phaseActive":state.phase_active})
        }
        Input::CorrectLegendary {
            remaining,
            reason,
            unlock_action_id,
            reopen_window_id,
        } => {
            let legendary = profile.legendary.as_ref().ok_or_else(Problem::missing)?;
            let reason = correction_reason(&reason)?;
            let maximum = legendary.maximum(state.in_lair);
            if remaining > maximum {
                return Err(Problem::bad("Il saldo supera il massimo della creatura."));
            }
            if let Some(action) = &unlock_action_id
                && !state.legendary_repeated.remove(action)
            {
                return Err(unavailable());
            }
            if let Some(id) = reopen_window_id {
                if !stored.enc.active_visit() {
                    return Err(unavailable());
                }
                let window = stored
                    .enc
                    .legendary_window
                    .as_mut()
                    .filter(|w| w.id == id)
                    .ok_or_else(unavailable)?;
                if !window.spent.remove(&participant_id) {
                    return Err(unavailable());
                }
            }
            let before = maximum.saturating_sub(state.legendary_spent);
            state.legendary_spent = maximum - remaining;
            json!({"operation":"correctLegendary","reason":reason,"before":before,"after":remaining,
                "unlockActionId":unlock_action_id,"reopenWindowId":reopen_window_id})
        }
        Input::SetLair { in_lair, reason } => {
            profile
                .legendary
                .as_ref()
                .and_then(|rule| rule.lair_maximum)
                .ok_or_else(Problem::missing)?;
            let reason = correction_reason(&reason)?;
            let before = state.in_lair;
            state.in_lair = in_lair;
            json!({"operation":"setLair","reason":reason,"before":before,"after":in_lair})
        }
    };
    state.store(&mut stored.enc.participants[index]);
    Ok(detail)
}

fn set_state(
    member: &mut Value,
    state: &mut State,
    definition: &CreatureState,
    enabled: bool,
    encounter: Uuid,
    participant: Uuid,
) -> Result<()> {
    if enabled == state.active_states.contains(&definition.id) {
        return Ok(());
    }
    if enabled {
        state.active_states.insert(definition.id.clone());
        if definition.restrained || definition.resists_all_damage {
            let mut effects = Effects::read(member.get("ruleEffects"))?;
            let modifier = definition
                .resists_all_damage
                .then(|| json!({"kind":"resistance","damageType":null}));
            let applied = effects.edit(Edit::Apply(
                json!({"name":definition.label,"description":"",
                "concentration":false,"condition":definition.restrained.then_some("restrained"),
                "modifiers":modifier.into_iter().collect::<Vec<_>>()}),
            ))?;
            let id = uid(&applied.detail()["after"], "id").ok_or_else(Problem::internal)?;
            state.state_effects.insert(definition.id.clone(), id);
            member["ruleEffects"] = effects.value();
        }
    } else {
        state.active_states.remove(&definition.id);
        if let Some(id) = state.state_effects.remove(&definition.id) {
            let mut effects = Effects::read(member.get("ruleEffects"))?;
            effects.settle_cast(id, None, encounter, participant)?;
            member["ruleEffects"] = effects.value();
        }
    }
    Ok(())
}

/// Evaluate the transition against the result of the damage, before any derived
/// effects or concentration rules observe the new hit point total.
pub(super) fn phase_at_zero(
    member: &Value,
    before: u32,
    after: u32,
    maximum: u32,
) -> Result<Option<Value>> {
    if before == 0 || after != 0 {
        return Ok(None);
    }
    let Some(profile) = Profile::read(member)? else {
        return Ok(None);
    };
    let Some(phase) = profile.phase else {
        return Ok(None);
    };
    if State::read(member)?.phase_used || dead(member) {
        return Ok(None);
    }
    Ok(Some(
        json!({"name":label(&member["statBlock"],"traits",phase.trait_index),
        "restoredHp":phase.restored_hp.min(maximum),"recharged":phase.recharge,
        "summonPending":phase.summon.is_some()}),
    ))
}

pub(super) fn start_phase(member: &mut Value, transition: &Value) -> Result<()> {
    let mut state = State::read(member)?;
    state.phase_used = true;
    state.phase_active = true;
    state.phase_minutes = 0;
    state.phase_summon_pending = transition["summonPending"] == true;
    for id in transition["recharged"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        state.recharge.remove(id);
    }
    state.store(member);
    Ok(())
}

pub(super) fn take_phase_summon(member: &mut Value) -> Result<PhaseSummon> {
    let mut state = State::read(member)?;
    if !state.phase_summon_pending || !state.phase_active || dead(member) {
        return Err(unavailable());
    }
    let summon = Profile::read(member)?
        .and_then(|profile| profile.phase)
        .and_then(|phase| phase.summon)
        .ok_or_else(unavailable)?;
    state.phase_summon_pending = false;
    state.store(member);
    Ok(summon)
}

fn correction_reason(reason: &str) -> Result<&str> {
    let reason = reason.trim();
    if reason.is_empty() || reason.chars().count() > 500 {
        return Err(Problem::bad("Indica un motivo valido per la correzione."));
    }
    Ok(reason)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_spent_flags_keep_the_original_availability() {
        let mut row: RechargeState =
            serde_json::from_value(json!({"used":true,"lastRoll":3})).unwrap();
        assert_eq!(row.spent(), 1);
        assert_eq!(row.last_roll, Some(3));
        row.set_spent(0);
        assert_eq!(row.spent(), 0);
        assert!(json!(row).get("used").is_none());
    }

    #[test]
    fn phase_starts_once_and_preserves_unrelated_counts() {
        let mut row = json!({"hp":10,"maxHp":30,"statBlock":{
            "traits":[{"name":"Fase di prova"}], "actions":[{"name":"Scintilla"},{"name":"Lampo"}],
            "actionEconomy":{"version":1,"phase":{"traitIndex":0,"restoredHp":22,"recovery":"shortOrLongRest","recharge":["spark"]},
                "recharge":[{"id":"spark","section":"actions","index":0,"minimum":5},
                            {"id":"flash","section":"actions","index":1,"minimum":6}]}
        },"creatureActionState":{"recharge":{"spark":{"used":true},"flash":{"spent":1}}}});
        assert!(phase_at_zero(&row, 0, 0, 30).unwrap().is_none());
        assert!(phase_at_zero(&row, 10, 1, 30).unwrap().is_none());
        let transition = phase_at_zero(&row, 10, 0, 30).unwrap().unwrap();
        assert_eq!(transition["restoredHp"], 22);
        assert!(row["creatureActionState"].get("phaseUsed").is_none());
        start_phase(&mut row, &transition).unwrap();
        let state = State::read(&row).unwrap();
        assert!(state.phase_active && state.phase_used);
        assert!(!state.recharge.contains_key("spark"));
        assert_eq!(state.recharge["flash"].spent(), 1);
        assert!(phase_at_zero(&row, 10, 0, 30).unwrap().is_none());
    }
}
