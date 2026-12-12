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

#[derive(Clone, Copy)]
pub(in crate::platform) enum OwnTurn {
    Physical,
    Unavailable,
    Observed {
        visit: (Uuid, i32),
        token: AbilityTurn,
    },
}

async fn load_for_ability(tx: &mut Tx<'_>, campaign: Uuid, lock: bool) -> Result<Option<Stored>> {
    if lock {
        // Cover the absence of an encounter as well as an existing row.
        // Turn commands take the encounter lock before character sheets.
        sqlx::query("SELECT pg_advisory_xact_lock_shared(hashtextextended($1,58))")
            .bind(campaign.to_string())
            .execute(&mut **tx)
            .await?;
    }
    load(tx, campaign, None, lock).await
}

fn character_index(encounter: &Stored, character: Uuid, actor: &game::GameActor) -> Option<usize> {
    encounter.enc.participants.iter().position(|member| {
        uid(member, "characterId") == Some(character)
            && (actor.is_dm
                || (uid(member, "account") == Some(actor.account_id)
                    && uid(member, "epoch") == Some(actor.membership_epoch)))
    })
}

impl AbilityCombat {
    pub(in crate::platform) fn encounter_id(&self) -> Uuid {
        self.encounter.enc.id
    }

    pub(in crate::platform) fn encounter_version(&self) -> (Uuid, i32) {
        (self.encounter_id(), self.encounter.revision)
    }

    pub(in crate::platform) fn mounted(&self, session: Option<Uuid>) -> bool {
        session.is_none_or(|id| id == self.encounter.session)
            && uid(&self.encounter.enc.participants[self.index], "id")
                .is_some_and(|id| super::mounted::mount_of(&self.encounter, id).is_some())
    }

    pub(in crate::platform) async fn read(
        tx: &mut Tx<'_>,
        campaign: Uuid,
        character: Uuid,
        actor: &game::GameActor,
        lock: bool,
    ) -> Result<Option<Self>> {
        let Some(encounter) = load_for_ability(tx, campaign, lock).await? else {
            return Ok(None);
        };
        Ok(character_index(&encounter, character, actor).map(|index| Self { encounter, index }))
    }

    pub(in crate::platform) async fn read_own_turn(
        tx: &mut Tx<'_>,
        campaign: Uuid,
        character: Uuid,
        actor: &game::GameActor,
        lock: bool,
    ) -> Result<OwnTurn> {
        let Some(encounter) = load_for_ability(tx, campaign, lock)
            .await?
            .filter(|encounter| encounter.enc.phase == Phase::Running)
        else {
            return Ok(OwnTurn::Physical);
        };
        if let Some(index) = character_index(&encounter, character, actor) {
            let combat = Self { encounter, index };
            return Ok(combat
                .own_turn_visit()
                .map_or(OwnTurn::Unavailable, |visit| OwnTurn::Observed {
                    visit,
                    token: combat.turn(),
                }));
        }
        // A character suspended from this encounter still has observed turn history.
        let participated = sqlx::query_scalar(
            "SELECT EXISTS(SELECT FROM grimoria.combat_character_participations
                           WHERE encounter_id=$1 AND character_id=$2)",
        )
        .bind(encounter.enc.id)
        .bind(character)
        .fetch_one(&mut **tx)
        .await?;
        Ok(if participated {
            OwnTurn::Unavailable
        } else {
            OwnTurn::Physical
        })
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
            && self.encounter.is_acting(participant)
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

impl AbilityCombat {
    /// The sequence is kept on the server. An opaque turn token can be exposed
    /// to the caster without disclosing unseen participants or how many acted.
    pub(in crate::platform) fn casting_boundary(&self) -> Option<(Uuid, i32)> {
        let encounter = &self.encounter.enc;
        (encounter.phase == Phase::Running && encounter.frontier == encounter.cursor)
            .then_some((encounter.id, encounter.frontier))
    }

    pub(in crate::platform) fn own_cast_round(&self) -> Option<(Uuid, i32)> {
        let (encounter, _) = self.own_turn_visit()?;
        Some((encounter, self.encounter.enc.round))
    }

    fn own_turn_visit(&self) -> Option<(Uuid, i32)> {
        let visit = self.casting_boundary()?;
        self.encounter
            .is_acting(self.turn().participant_id)
            .then_some(visit)
    }

    pub(in crate::platform) fn own_attack_visit(&self, session: Uuid) -> Option<(Uuid, i32, Uuid)> {
        let (encounter, visit) = self.casting_boundary()?;
        let participant = self.turn().participant_id;
        (self.encounter.session == session
            && self.encounter.enc.turn_members.contains(&participant))
        .then_some((encounter, visit, participant))
    }

    pub(in crate::platform) fn live_boundary(&self, session: Uuid) -> bool {
        self.encounter.session == session && self.casting_boundary().is_some()
    }

    pub(in crate::platform) fn until_next_start(&self, character: Uuid) -> Duration {
        self.until_next_boundary(character, Anchor::TurnStart)
    }

    pub(in crate::platform) fn resume_cast_duration(
        &self,
        duration: &mut Duration,
        character: Uuid,
    ) -> Result<()> {
        let Some((encounter, _)) = self.own_cast_round() else {
            return Err(Problem::conflict(
                "Riprendi la durata durante il turno effettivo del portatore.",
            ));
        };
        duration.resume(encounter, self.turn().participant_id, Some(character))
    }

    pub(in crate::platform) fn until_next_boundary(
        &self,
        character: Uuid,
        anchor: Anchor,
    ) -> Duration {
        let Some((encounter, _)) = self.casting_boundary() else {
            return Duration::unanchored_at(character, anchor, 1);
        };
        let duration = Duration::new(
            encounter,
            self.turn().participant_id,
            Some(character),
            anchor,
            1,
        );
        if anchor == Anchor::TurnEnd && self.own_cast_round().is_some() {
            duration.after_current_end()
        } else {
            duration
        }
    }

    pub(in crate::platform) fn casting_targets(
        &self,
        actor: &game::GameActor,
        character: Uuid,
    ) -> Vec<Value> {
        let projected = if actor.is_dm {
            json!({"participants": self.encounter.enc.participants})
        } else {
            let viewer = projection::Viewer {
                account: actor.account_id,
                epoch: actor.membership_epoch,
                character,
            };
            projection::player(&self.encounter, &viewer, &Default::default())
        };
        projected["participants"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|row| {
                let id = uid(row, "id")?;
                let original =
                    self.encounter.enc.participants.iter().find(|p| {
                        uid(p, "id") == Some(id) || uid(p, "presentationId") == Some(id)
                    })?;
                if original["kind"] == "character" {
                    return None;
                }
                let mut target = json!({"kind":"creature","id":id,"name":row["name"]});
                if let Some(kind) = row.get("creatureType") {
                    target["creatureType"] = kind.clone();
                }
                Some(target)
            })
            .collect()
    }

    pub(in crate::platform) fn casting_creature_identity(
        &self,
        alias: Uuid,
    ) -> Option<(Uuid, &str, bool)> {
        let original = self.encounter.enc.participants.iter().find(|p| {
            p["kind"] != "character"
                && p["dead"] != true
                && suppression::present(p)
                && (uid(p, "id") == Some(alias) || uid(p, "presentationId") == Some(alias))
        })?;
        Some((
            uid(original, "id")?,
            original.pointer("/statBlock/type")?.as_str()?,
            original["visibility"]["creatureType"] == true,
        ))
    }

    pub(in crate::platform) async fn spell_payment(
        &mut self,
        tx: &mut Tx<'_>,
        campaign: Uuid,
        actor: &game::GameActor,
        pool: &str,
        recorded: Option<Uuid>,
        spend: bool,
    ) -> Result<Value> {
        self.pay(
            tx,
            campaign,
            actor,
            pool,
            recorded,
            spend,
            rules::PaymentPurpose::Cast,
        )
        .await
    }

    pub(in crate::platform) async fn spend_form_action(
        &mut self,
        tx: &mut Tx<'_>,
        campaign: Uuid,
        actor: &game::GameActor,
    ) -> Result<()> {
        self.pay_ability(tx, campaign, actor, "action", true)
            .await?;
        Ok(())
    }

    pub(in crate::platform) async fn pay_ability(
        &mut self,
        tx: &mut Tx<'_>,
        campaign: Uuid,
        actor: &game::GameActor,
        pool: &str,
        spend: bool,
    ) -> Result<Value> {
        self.pay(
            tx,
            campaign,
            actor,
            pool,
            None,
            spend,
            rules::PaymentPurpose::Ability,
        )
        .await
    }

    pub(in crate::platform) async fn attack_action_payment(
        &mut self,
        tx: &mut Tx<'_>,
        campaign: Uuid,
        actor: &game::GameActor,
        pool: &str,
        recorded: Option<Uuid>,
    ) -> Result<Value> {
        self.pay(
            tx,
            campaign,
            actor,
            pool,
            recorded,
            true,
            rules::PaymentPurpose::Attack,
        )
        .await
    }

    async fn pay(
        &mut self,
        tx: &mut Tx<'_>,
        campaign: Uuid,
        actor: &game::GameActor,
        pool: &str,
        recorded: Option<Uuid>,
        spend: bool,
        purpose: rules::PaymentPurpose,
    ) -> Result<Value> {
        let before = self.encounter.clone();
        let ctx = self.encounter.context(&Scope {
            campaign,
            actor,
            cmd: None,
        });
        let result = rules::payment(
            tx,
            &ctx,
            &mut self.encounter.enc.participants[self.index],
            pool,
            recorded,
            spend,
            purpose,
        )
        .await?;
        if spend {
            self.encounter.persist(tx).await?;
            projection::notify(tx, campaign, Some(&before), Some(&self.encounter)).await?;
        }
        Ok(result)
    }
}
