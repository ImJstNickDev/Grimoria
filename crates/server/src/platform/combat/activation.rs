use super::{model::uid, *};
use crate::platform::game::effects::timing::{Anchor, Duration};

/// This token is scoped to the participant. It reveals no encounter-wide revision
/// or changes made by participants whose turns are hidden.
#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::platform) struct AbilityTurn {
    encounter_id: Uuid,
    participant_id: Uuid,
    action_revision: i32,
}

pub(in crate::platform) struct AbilityCombat {
    encounter: Stored,
    index: usize,
}

impl AbilityCombat {
    pub(in crate::platform) async fn read(
        tx: &mut Tx<'_>,
        campaign: Uuid,
        character: Uuid,
        actor: &game::GameActor,
        lock: bool,
    ) -> Result<Option<Self>> {
        if lock {
            // Cover the absence of an encounter as well as an existing row.
            // Turn commands take the encounter lock before character sheets.
            sqlx::query("SELECT pg_advisory_xact_lock_shared(hashtextextended($1,58))")
                .bind(campaign.to_string())
                .execute(&mut **tx)
                .await?;
        }
        let Some(encounter) = load(tx, campaign, None, lock).await? else {
            return Ok(None);
        };
        let Some(index) = encounter
            .enc
            .participants
            .iter()
            .position(|member| uid(member, "characterId") == Some(character))
        else {
            return Ok(None);
        };
        if !actor.is_dm
            && (uid(&encounter.enc.participants[index], "account") != Some(actor.account_id)
                || uid(&encounter.enc.participants[index], "epoch") != Some(actor.membership_epoch))
        {
            return Ok(None);
        }
        Ok(Some(Self { encounter, index }))
    }

    pub(in crate::platform) fn turn(&self) -> AbilityTurn {
        AbilityTurn {
            encounter_id: self.encounter.enc.id,
            participant_id: uid(&self.encounter.enc.participants[self.index], "id")
                .unwrap_or_default(),
            action_revision: rules::action_revision(&self.encounter.enc.participants[self.index]),
        }
    }

    pub(in crate::platform) fn duration(&self, character: Uuid, rounds: u32) -> Duration {
        let member = &self.encounter.enc.participants[self.index];
        if let Some(participant) = uid(member, "id")
            && self.encounter.enc.phase == Phase::Running
            && self.encounter.enc.frontier == self.encounter.enc.cursor
            && self.encounter.enc.turn_members.contains(&participant)
        {
            Duration::new(
                self.encounter.enc.id,
                participant,
                Some(character),
                Anchor::ActivatorReturn,
                rounds,
            )
        } else {
            Duration::unanchored(character, rounds)
        }
    }

    pub(in crate::platform) async fn bonus_available(
        &self,
        tx: &mut Tx<'_>,
        campaign: Uuid,
        actor: &game::GameActor,
    ) -> Result<bool> {
        let scope = Scope {
            campaign,
            actor,
            cmd: None,
        };
        rules::ability_bonus_available(
            tx,
            &self.encounter.context(&scope),
            &self.encounter.enc.participants[self.index],
        )
        .await
    }

    pub(in crate::platform) async fn spend_bonus(
        &mut self,
        tx: &mut Tx<'_>,
        campaign: Uuid,
        actor: &game::GameActor,
    ) -> Result<Value> {
        let scope = Scope {
            campaign,
            actor,
            cmd: None,
        };
        let before = self.encounter.clone();
        let context = self.encounter.context(&scope);
        let detail = rules::spend_ability_bonus(
            tx,
            &context,
            &mut self.encounter.enc.participants[self.index],
        )
        .await?;
        self.encounter.persist(tx).await?;
        projection::notify(tx, campaign, Some(&before), Some(&self.encounter)).await?;
        Ok(detail)
    }
}
