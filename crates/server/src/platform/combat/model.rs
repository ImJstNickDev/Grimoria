use super::{Problem, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Mode {
    Public,
    Discover,
    #[default]
    Hidden,
}

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Visibility {
    pub identity: bool,
    pub creature_type: bool,
    pub initiative: bool,
    pub health: bool,
    pub conditions: bool,
    pub death: bool,
}
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Reference {
    pub entry_id: String,
    pub release_id: Uuid,
    pub revision: i32,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Seed {
    pub name: String,
    pub kind: String,
    pub quantity: usize,
    pub max_hp: Option<i64>,
    pub armor_class: Option<i64>,
    pub speed_feet: Option<i64>,
    pub group: Option<String>,
    pub controller: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creator_binding: Option<bool>,
    #[serde(default)]
    pub shared_turn: bool,
    pub reference: Option<Reference>,
    #[serde(default)]
    pub visibility: Visibility,
    #[serde(default)]
    pub notes: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub creature_progression: Option<super::creature_focus::Progression>,
}
impl Seed {
    pub fn validate(&self) -> Result<()> {
        if self.name.trim().is_empty()
            || self.name.chars().count() > 140
            || self.notes.chars().count() > 8000
            || self.group.as_deref().unwrap_or("").chars().count() > 100
            || !(1..=100).contains(&self.quantity)
            || self.max_hp.is_some_and(|v| !(1..=1_000_000).contains(&v))
            || self.armor_class.is_some_and(|v| !(0..=1000).contains(&v))
            || self.speed_feet.is_some_and(|v| !(0..=10000).contains(&v))
            || !matches!(
                self.kind.as_str(),
                "enemy" | "ally" | "neutral" | "familiar" | "summon"
            )
            || (self.shared_turn && self.controller.is_none())
            || (self.creator_binding == Some(true)
                && (self.controller.is_none()
                    || self.reference.is_none()
                    || !matches!(self.kind.as_str(), "ally" | "familiar" | "summon")))
            || (self.reference.is_none() && self.max_hp.is_none())
        {
            return Err(Problem::bad(
                "Controlla nome, quantità, controllore e statistiche della creatura.",
            ));
        }
        Ok(())
    }
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(super) struct Definition {
    pub title: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub mode: Mode,
    #[serde(default)]
    pub creatures: Vec<Seed>,
}
impl Definition {
    pub fn check(&self) -> Result<()> {
        if self.title.trim().is_empty()
            || self.title.chars().count() > 160
            || self.notes.chars().count() > 16000
            || self.creatures.len() > 100
        {
            return Err(Problem::bad(
                "Verifica il titolo, le note e il numero di creature.",
            ));
        }
        for c in &self.creatures {
            c.validate()?;
        }
        if self.creatures.iter().map(|c| c.quantity).sum::<usize>() > 150 {
            return Err(Problem::bad(
                "Un incontro può contenere al massimo 150 partecipanti.",
            ));
        }
        Ok(())
    }
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(super) struct Row {
    pub id: Uuid,
    pub name: String,
    pub total: Option<i32>,
    pub members: Vec<Uuid>,
}
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(super) enum Phase {
    Preparation,
    Initiative,
    Running,
    Concluded,
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(super) struct Encounter {
    pub id: Uuid,
    pub title: String,
    pub notes: String,
    pub mode: Mode,
    pub phase: Phase,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub revised_movement: bool,
    pub round: i32,
    pub current_row: Option<Uuid>,
    #[serde(default)]
    pub turn_members: Vec<Uuid>,
    #[serde(default)]
    pub ended_turn_members: BTreeSet<Uuid>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sphere_ends: Vec<super::creature_sphere::EndOpportunity>,
    #[serde(default)]
    pub legendary_window: Option<super::creature_actions::LegendaryWindow>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub help: Vec<super::help::Help>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scene_choices: Vec<super::scene_branches::Choice>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub vehicles: Vec<super::vehicles::Vehicle>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub created_objects: Vec<super::created_objects::Object>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub mounted: BTreeMap<Uuid, Uuid>,
    pub rows: Vec<Row>,
    pub participants: Vec<Value>,
    pub discovered: BTreeSet<Uuid>,
    pub cycle: i32,
    pub cursor: i32,
    pub frontier: i32,
    pub acted: BTreeSet<Uuid>,
}
impl Encounter {
    pub fn new(title: String, mode: Mode) -> Self {
        Self {
            id: Uuid::new_v4(),
            title,
            notes: String::new(),
            mode,
            phase: Phase::Preparation,
            revised_movement: false,
            round: 0,
            current_row: None,
            turn_members: vec![],
            ended_turn_members: BTreeSet::new(),
            sphere_ends: vec![],
            legendary_window: None,
            help: Vec::new(),
            scene_choices: Vec::new(),
            vehicles: Vec::new(),
            created_objects: Vec::new(),
            mounted: BTreeMap::new(),
            rows: vec![],
            participants: vec![],
            discovered: BTreeSet::new(),
            cycle: 0,
            cursor: 0,
            frontier: 0,
            acted: BTreeSet::new(),
        }
    }
    pub fn active_visit(&self) -> bool {
        self.phase == Phase::Running && self.frontier == self.cursor
    }

    pub fn is_boundary_member(&self, id: Uuid) -> bool {
        self.turn_members.contains(&id)
            && (self.cursor != self.frontier || !self.ended_turn_members.contains(&id))
    }

    pub fn is_acting(&self, id: Uuid) -> bool {
        self.is_boundary_member(id)
            && self.participant(id).is_ok_and(|member| {
                !crate::platform::game::transformation::object::is_effective(member)
            })
    }

    pub fn row_mut(&mut self, id: Uuid) -> Result<&mut Row> {
        self.rows
            .iter_mut()
            .find(|r| r.id == id)
            .ok_or_else(Problem::missing)
    }
    pub fn participant(&self, id: Uuid) -> Result<&Value> {
        self.participants
            .iter()
            .find(|p| uid(p, "id") == Some(id))
            .ok_or_else(Problem::missing)
    }
    pub fn participant_mut(&mut self, id: Uuid) -> Result<&mut Value> {
        self.participants
            .iter_mut()
            .find(|p| uid(p, "id") == Some(id))
            .ok_or_else(Problem::missing)
    }
    pub fn sort(&mut self) {
        self.rows.sort_by_key(|row| std::cmp::Reverse(row.total));
    }
    pub fn unlink(&mut self, id: Uuid) {
        for r in &mut self.rows {
            r.members.retain(|m| *m != id);
        }
        self.rows.retain(|r| !r.members.is_empty());
    }
}
pub(super) fn uid(v: &Value, key: &str) -> Option<Uuid> {
    v[key].as_str()?.parse().ok()
}
pub(super) fn required(v: &Value, key: &str) -> Result<Uuid> {
    uid(v, key).ok_or_else(|| Problem::bad("Seleziona un elemento valido."))
}
pub(super) fn decode<T: serde::de::DeserializeOwned>(v: Value) -> Result<T> {
    serde_json::from_value(v).map_err(|_| Problem::bad("Controlla i parametri del comando."))
}
