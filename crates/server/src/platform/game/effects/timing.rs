#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching_real_boundary_counts_only_its_anchor_and_encounter() {
        let encounter = Uuid::new_v4();
        let owner = Uuid::new_v4();
        let other = Uuid::new_v4();
        let mut duration = Duration::new(encounter, owner, None, Anchor::TurnEnd, 2);
        assert!(!duration.tick(Uuid::new_v4(), owner, Boundary::End));
        assert!(!duration.tick(encounter, other, Boundary::End));
        assert!(!duration.tick(encounter, owner, Boundary::Start));
        assert_eq!(duration.rounds_remaining, 2);
        assert!(!duration.tick(encounter, owner, Boundary::End));
        assert_eq!(duration.rounds_remaining, 1);
        assert!(duration.tick(encounter, owner, Boundary::End));
    }

    #[test]
    fn end_of_next_turn_survives_the_current_end_and_a_reload() {
        let encounter = Uuid::new_v4();
        let owner = Uuid::new_v4();
        let effect = Duration::new(encounter, owner, None, Anchor::TurnEnd, 1).after_current_end();
        let mut duration: Duration =
            serde_json::from_value(serde_json::to_value(effect).unwrap()).unwrap();
        assert!(!duration.tick(encounter, Uuid::new_v4(), Boundary::End));
        assert!(!duration.tick(encounter, owner, Boundary::End));
        assert_eq!(duration.rounds_remaining, 1);
        assert!(duration.tick(encounter, owner, Boundary::End));
    }

    #[test]
    fn suspended_effect_resumes_selectively_from_its_residue() {
        let old_encounter = Uuid::new_v4();
        let new_encounter = Uuid::new_v4();
        let character = Uuid::new_v4();
        let old_anchor = Uuid::new_v4();
        let new_anchor = Uuid::new_v4();
        let mut duration = Duration::new(
            old_encounter,
            old_anchor,
            Some(character),
            Anchor::ActivatorReturn,
            3,
        );
        assert!(duration.suspend(old_encounter));
        assert!(!duration.tick(new_encounter, new_anchor, Boundary::Start));
        assert_eq!(duration.rounds_remaining, 3);
        assert_eq!(duration.view(false)["status"], "suspended");
        assert!(
            !duration
                .view(false)
                .as_object()
                .unwrap()
                .contains_key("anchorParticipantId")
        );
        duration
            .resume(new_encounter, new_anchor, Some(character))
            .unwrap();
        assert!(!duration.tick(new_encounter, new_anchor, Boundary::Start));
        assert_eq!(duration.rounds_remaining, 2);
        assert!(
            duration
                .resume(new_encounter, new_anchor, Some(character))
                .is_err()
        );
    }
}

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::platform::{Problem, Result};

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Anchor {
    ActivatorReturn,
    TurnStart,
    TurnEnd,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Boundary {
    Start,
    End,
}

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum Status {
    Counting,
    Suspended,
}

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Duration {
    pub(crate) anchor: Anchor,
    pub(crate) anchor_participant_id: Uuid,
    pub(crate) anchor_character_id: Option<Uuid>,
    pub(crate) encounter_id: Uuid,
    pub(crate) rounds_remaining: u32,
    status: Status,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    skip_current_end: bool,
}

impl Duration {
    pub(crate) fn unanchored(character: Uuid, rounds_remaining: u32) -> Self {
        Self::unanchored_at(character, Anchor::ActivatorReturn, rounds_remaining)
    }

    pub(crate) fn unanchored_at(character: Uuid, anchor: Anchor, rounds_remaining: u32) -> Self {
        Self {
            anchor,
            anchor_participant_id: Uuid::nil(),
            anchor_character_id: Some(character),
            encounter_id: Uuid::nil(),
            rounds_remaining,
            skip_current_end: false,
            status: Status::Suspended,
        }
    }

    pub(crate) fn unanchored_participant(
        participant: Uuid,
        anchor: Anchor,
        rounds_remaining: u32,
    ) -> Self {
        Self {
            anchor,
            anchor_participant_id: participant,
            anchor_character_id: None,
            encounter_id: Uuid::nil(),
            rounds_remaining,
            skip_current_end: false,
            status: Status::Suspended,
        }
    }

    pub(crate) fn new(
        encounter_id: Uuid,
        anchor_participant_id: Uuid,
        anchor_character_id: Option<Uuid>,
        anchor: Anchor,
        rounds_remaining: u32,
    ) -> Self {
        Self {
            anchor,
            anchor_participant_id,
            anchor_character_id,
            encounter_id,
            rounds_remaining,
            skip_current_end: false,
            status: Status::Counting,
        }
    }

    pub(crate) fn after_current_end(mut self) -> Self {
        self.skip_current_end = true;
        self
    }

    pub(crate) fn after_current_start(mut self) -> Self {
        self.skip_current_end = true;
        self
    }

    pub(crate) fn counting(&self) -> bool {
        self.status == Status::Counting
    }

    pub(crate) fn matches(&self, encounter: Uuid, member: Uuid, boundary: Boundary) -> bool {
        self.counting()
            && self.encounter_id == encounter
            && self.anchor_participant_id == member
            && boundary
                == match self.anchor {
                    Anchor::TurnEnd => Boundary::End,
                    Anchor::ActivatorReturn | Anchor::TurnStart => Boundary::Start,
                }
    }

    pub(crate) fn tick(&mut self, encounter: Uuid, member: Uuid, boundary: Boundary) -> bool {
        if !self.matches(encounter, member, boundary) {
            return false;
        }
        if std::mem::take(&mut self.skip_current_end) {
            return false;
        }
        self.rounds_remaining = self.rounds_remaining.saturating_sub(1);
        self.rounds_remaining == 0
    }

    pub(crate) fn suspend(&mut self, encounter: Uuid) -> bool {
        if self.encounter_id != encounter || !self.counting() {
            return false;
        }
        self.skip_current_end = false;
        self.status = Status::Suspended;
        true
    }

    pub(crate) fn elapse_suspended(&mut self, rounds: u32) -> Result<bool> {
        if self.counting() || rounds == 0 || self.rounds_remaining == 0 {
            return Err(Problem::conflict(
                "Indica il tempo di gioco trascorso per una durata sospesa.",
            ));
        }
        self.rounds_remaining = self.rounds_remaining.saturating_sub(rounds);
        Ok(self.rounds_remaining == 0)
    }

    pub(crate) fn resume(
        &mut self,
        encounter: Uuid,
        member: Uuid,
        character: Option<Uuid>,
    ) -> Result<()> {
        if self.counting() || self.rounds_remaining == 0 {
            return Err(Problem::conflict(
                "Solo un effetto sospeso può riprendere il conteggio.",
            ));
        }
        self.encounter_id = encounter;
        self.anchor_participant_id = member;
        self.anchor_character_id = character;
        self.status = Status::Counting;
        Ok(())
    }

    pub(crate) fn view(&self, show_anchor_participant: bool) -> Value {
        let mut projection = json!({
            "anchor": self.anchor,
            "status": self.status,
            "roundsRemaining": self.rounds_remaining,
        });
        if show_anchor_participant && !self.anchor_participant_id.is_nil() {
            projection["anchorParticipantId"] = json!(self.anchor_participant_id);
        }
        projection
    }
}
