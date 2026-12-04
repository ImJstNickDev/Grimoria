//! The encounter and the character sheet share effect records and history.

use grimoria_compendium::builder::DerivedValue;

use super::*;
use crate::platform::game::effects::timing::{Boundary, Duration};

#[derive(Default)]
pub(crate) struct Tags {
    pub(crate) no_actions: bool,
    pub(crate) no_movement: bool,
    pub(crate) haste: bool,
    pub(crate) slow: bool,
    pub(crate) prone: bool,
}

pub(crate) struct Effects(Vec<Effect>);

pub(crate) enum Edit {
    Apply(Value),
    Correct(Uuid, Value),
    Anchor(Uuid, Duration),
    Resume(Uuid, Uuid, Uuid, Option<Uuid>),
    End(Uuid),
}

pub(crate) struct Change {
    kind: &'static str,
    previous: Option<Effect>,
    next: Option<Effect>,
}

impl Change {
    pub(crate) fn detail(&self) -> Value {
        json!({
            "operation":self.kind,
            "before":self.previous.as_ref().map(Effect::event_snapshot),
            "after":self.next.as_ref().map(Effect::event_snapshot)
        })
    }
}

impl Effects {
    pub(crate) fn read(value: Option<&Value>) -> Result<Self> {
        Ok(Self(decode_effects(value)?))
    }

    pub(crate) fn value(&self) -> Value {
        json!(self.0)
    }

    pub(crate) fn duration(&self, effect: Uuid) -> Option<&Duration> {
        self.0
            .iter()
            .find(|row| row.id == effect)?
            .duration
            .as_ref()
    }

    pub(in crate::platform) async fn attach_cast(
        &mut self,
        tx: &mut Tx<'_>,
        request: CatalogEffect<'_>,
    ) -> Result<()> {
        let effect = exact_effect(tx, request).await?;
        if effect
            .lifecycle
            .as_ref()
            .is_some_and(lifecycle::Lifecycle::requires_unarmored)
        {
            return Err(Problem::conflict(
                "L’armatura indossata dalla creatura richiede una decisione al tavolo.",
            ));
        }
        self.0.push(effect);
        Ok(())
    }

    pub(in crate::platform) fn cast_consequence(
        &self,
        id: Uuid,
        duration: Duration,
    ) -> Option<Value> {
        self.0
            .iter()
            .find(|effect| effect.id == id)
            .and_then(|effect| lifecycle::consequence(effect, duration))
            .map(|effect| json!(effect))
    }

    pub(in crate::platform) fn settle_cast(
        &mut self,
        id: Uuid,
        consequence: Option<Value>,
        encounter: Uuid,
        participant: Uuid,
    ) -> Result<bool> {
        let before = self.0.len();
        self.0.retain(|effect| effect.id != id);
        if self.0.len() == before {
            return Ok(false);
        }
        if let Some(consequence) = consequence {
            let mut effect: Effect =
                serde_json::from_value(consequence).map_err(|_| Problem::internal())?;
            if effect
                .duration
                .as_ref()
                .is_some_and(|duration| duration.encounter_id != encounter)
            {
                effect.duration = Some(Duration::unanchored_at(
                    participant,
                    timing::Anchor::TurnEnd,
                    1,
                ));
            }
            if !self.0.iter().any(|current| current.id == effect.id) {
                self.0.push(effect);
            }
        }
        Ok(true)
    }

    pub(crate) fn tags(&self) -> Tags {
        let mut tags = Tags::default();
        for rule in self.0.iter().filter_map(Effect::rule) {
            match rule {
                QualifiedRule::Condition(condition) => {
                    tags.no_actions |= condition.prevents_actions();
                    tags.no_movement |= condition.blocks_movement();
                    tags.prone |= condition == Condition::Prone;
                }
                QualifiedRule::Incapacitated2024 => tags.no_actions = true,
                QualifiedRule::Stunned2014 => {
                    tags.no_actions = true;
                    tags.no_movement = true;
                }
                QualifiedRule::Haste => tags.haste = true,
                QualifiedRule::Slow => tags.slow = true,
                _ => {}
            }
        }
        if self
            .0
            .iter()
            .any(|effect| effect.restrict_movement_and_actions)
        {
            tags.no_actions = true;
            tags.no_movement = true;
        }
        tags
    }

    pub(crate) fn breaks_concentration(&self) -> bool {
        self.0
            .iter()
            .filter_map(Effect::rule)
            .filter_map(QualifiedRule::condition)
            .any(Condition::prevents_actions)
    }

    pub(crate) async fn on_ended(
        &mut self,
        tx: &mut Tx<'_>,
        campaign: Uuid,
        character: Uuid,
        changes: &[Change],
        at_start: bool,
    ) -> Result<()> {
        lifecycle::on_end(
            tx,
            campaign,
            character,
            &mut self.0,
            changes
                .iter()
                .filter(|change| change.kind == "character.effect_ended")
                .filter_map(|change| change.previous.as_ref())
                .collect(),
            at_start,
        )
        .await?;
        Ok(())
    }

    pub(crate) fn statistics(
        &self,
        armor: Option<u32>,
        speed: Option<u32>,
    ) -> Result<RuntimeStatistics> {
        let mut statistics = RuntimeStatistics::default();
        for (key, value) in [("armor.class", armor), ("movement.walk", speed)] {
            if let Some(value) = value {
                statistics.values.insert(
                    key.to_owned(),
                    DerivedValue {
                        base: f64::from(value),
                        value: f64::from(value),
                        unit: None,
                        contributions: Vec::new(),
                        override_value: None,
                    },
                );
            }
        }
        apply_statistics(&mut statistics, &json!({"effects":self.0}), &[])?;
        Ok(statistics)
    }

    pub(crate) fn projection(&self, pins: &[SheetReference], dm: bool) -> Vec<Value> {
        let mut rules = BTreeSet::new();
        self.0
            .iter()
            .map(|row| row.view(pins, &mut rules, dm))
            .collect()
    }

    pub(crate) fn names(&self) -> Vec<String> {
        self.0.iter().map(|row| row.title(None)).collect()
    }

    pub(crate) fn edit(&mut self, edit: Edit) -> Result<Change> {
        let affected = match edit {
            Edit::Apply(input) => {
                let effect = declared(input, Uuid::new_v4())?;
                self.0.push(effect.clone());
                return Ok(Change {
                    kind: "character.effect_applied",
                    previous: None,
                    next: Some(effect),
                });
            }
            Edit::Correct(id, _) | Edit::Anchor(id, _) | Edit::Resume(id, ..) | Edit::End(id) => id,
        };
        let index = self
            .0
            .iter()
            .position(|row| row.id == affected)
            .ok_or_else(Problem::missing)?;
        let current = &mut self.0[index];
        let previous = Some(current.clone());
        let kind = match edit {
            Edit::Correct(_, input) => {
                let mut after = declared(input, affected)?;
                if current.exhaustion.is_some() {
                    return Err(Problem::bad(
                        "Correggi l’Esaurimento dalla scheda del personaggio.",
                    ));
                }
                after.duration = current.duration.clone();
                after.concentration_id = current.concentration_id;
                after.concentration |= after.concentration_id.is_some();
                *current = after;
                "character.effect_corrected"
            }
            Edit::Anchor(_, duration) => {
                if current
                    .duration
                    .as_ref()
                    .is_some_and(|existing| !existing.counting())
                {
                    return Err(Problem::conflict(
                        "Riprendi il conteggio residuo dell’effetto sospeso.",
                    ));
                }
                current.duration = Some(duration);
                "character.effect_anchored"
            }
            Edit::Resume(_, encounter, anchor, character) => {
                current
                    .duration
                    .as_mut()
                    .ok_or_else(Problem::missing)?
                    .resume(encounter, anchor, character)?;
                "character.effect_resumed"
            }
            Edit::End(_) => {
                if current.exhaustion.is_some() {
                    return Err(Problem::bad(
                        "Termina l’Esaurimento dalla scheda del personaggio.",
                    ));
                }
                self.0.remove(index);
                return Ok(Change {
                    kind: "character.effect_ended",
                    previous,
                    next: None,
                });
            }
            Edit::Apply(_) => unreachable!(),
        };
        Ok(Change {
            kind,
            previous,
            next: Some(current.clone()),
        })
    }

    pub(crate) async fn apply_edit(
        &mut self,
        tx: &mut Tx<'_>,
        campaign: Uuid,
        character: Option<Uuid>,
        edit: Edit,
    ) -> Result<Vec<Change>> {
        let changes_definition = matches!(edit, Edit::Apply(_) | Edit::Correct(..));
        let mut primary = self.edit(edit)?;
        if changes_definition && let Some(next) = primary.next.as_mut() {
            declarative::hydrate(tx, campaign, character, primary.previous.as_ref(), next).await?;
            if next
                .lifecycle
                .as_ref()
                .is_some_and(lifecycle::Lifecycle::requires_unarmored)
            {
                return Err(Problem::bad(
                    "Applica la formula di Classe Armatura dalla scheda del bersaglio.",
                ));
            }
            let applied = self
                .0
                .iter_mut()
                .find(|e| e.id == next.id)
                .ok_or_else(Problem::internal)?;
            applied.definition = next.definition.clone();
            applied.lifecycle = next.lifecycle.clone();
            applied.restrict_movement_and_actions = next.restrict_movement_and_actions;
            applied.forced_incapacitation = next.forced_incapacitation;
        }
        let mut changes = vec![primary];
        changes.extend(
            declarative::end_incompatible(&mut self.0)
                .into_iter()
                .map(|previous| Change {
                    kind: "character.effect_ended",
                    previous: Some(previous),
                    next: None,
                }),
        );
        if let Some(character) = character {
            self.on_ended(tx, campaign, character, &changes, false)
                .await?;
        }
        Ok(changes)
    }

    pub(crate) fn boundary(
        &mut self,
        encounter: Uuid,
        members: &BTreeSet<Uuid>,
        boundary: Boundary,
    ) -> Vec<Change> {
        self.update_durations(|duration| {
            let member = duration.anchor_participant_id;
            if !members.contains(&member) || !duration.matches(encounter, member, boundary) {
                return None;
            }
            if duration.tick(encounter, member, boundary) {
                Some(("character.effect_expired", false))
            } else {
                Some(("character.effect_counted", true))
            }
        })
    }

    pub(crate) fn suspend(
        &mut self,
        encounter: Uuid,
        subject_removed: bool,
        removed: Option<Uuid>,
    ) -> Vec<Change> {
        self.update_durations(|duration| {
            if (subject_removed
                || removed.is_none()
                || removed == Some(duration.anchor_participant_id))
                && duration.suspend(encounter)
            {
                Some(("character.effect_suspended", true))
            } else {
                None
            }
        })
    }

    fn update_durations(
        &mut self,
        mut update: impl FnMut(&mut Duration) -> Option<(&'static str, bool)>,
    ) -> Vec<Change> {
        let mut changes = Vec::new();
        self.0.retain_mut(|effect| {
            let Some(mut duration) = effect.duration.clone() else {
                return true;
            };
            let Some((kind, keep)) = update(&mut duration) else {
                return true;
            };
            let previous = Some(effect.clone());
            effect.duration = Some(duration);
            let next = keep.then(|| effect.clone());
            changes.push(Change {
                kind,
                previous,
                next,
            });
            keep
        });
        changes
    }
}

fn declared(mut input: Value, id: Uuid) -> Result<Effect> {
    let fields = input
        .as_object_mut()
        .ok_or_else(|| Problem::bad("Effetto non valido."))?;
    fields.entry("description").or_insert(json!(""));
    fields.entry("concentration").or_insert(json!(false));
    fields.entry("modifiers").or_insert(json!([]));
    fields.entry("name").or_insert(json!(""));
    let input: EffectInput =
        serde_json::from_value(input).map_err(|_| Problem::bad("Effetto non valido."))?;
    if input.exhaustion_level.is_some() || input.concentration_id.is_some() {
        return Err(Problem::bad(
            "Applica legami di concentrazione ed Esaurimento dalla scheda.",
        ));
    }
    input.effect(id)
}

pub(crate) struct SheetEffects {
    pub(crate) character: Uuid,
    pub(crate) playable: bool,
    pub(crate) revision: i32,
    account: Uuid,
    pub(crate) effects: Effects,
}

pub(crate) async fn sheets(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    characters: &[Uuid],
    write: bool,
    encounter_filter: Option<Uuid>,
) -> Result<Vec<SheetEffects>> {
    if characters.is_empty() {
        return Ok(Vec::new());
    }
    let lock = if write {
        "FOR UPDATE OF c, s"
    } else {
        "FOR SHARE OF c, s"
    };
    let rows: Vec<(Uuid, Uuid, i32, bool, Option<Value>)> =
        sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT s.character_id,s.account_id,s.revision,
            c.status='active' AND COALESCE(l.death_state='alive',true), s.state->'effects'
         FROM grimoria.character_sheets s
         JOIN grimoria.characters c ON (c.campaign_id,c.id)=(s.campaign_id,s.character_id)
         LEFT JOIN grimoria.character_sheet_lifecycle l ON l.character_id=c.id
         WHERE s.campaign_id=$1 AND c.id = ANY($2)
           AND ($3::uuid IS NULL OR s.state->'effects' @> jsonb_build_array(
               jsonb_build_object('duration',jsonb_build_object('encounterId',$3,'status','counting'))))
         ORDER BY c.id {lock}"
        )))
        .bind(campaign)
        .bind(characters)
        .bind(encounter_filter)
        .fetch_all(&mut **tx)
        .await?;
    rows.into_iter()
        .map(|(character, account, revision, playable, effects)| {
            Ok(SheetEffects {
                character,
                account,
                revision,
                playable,
                effects: Effects::read(effects.as_ref())?,
            })
        })
        .collect()
}

impl SheetEffects {
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn persist(
        &self,
        tx: &mut Tx<'_>,
        campaign: Uuid,
        session: Uuid,
        actor: &GameActor,
        command_id: Option<Uuid>,
        changes: &[Change],
    ) -> Result<()> {
        for change in changes {
            if let Some(next) = &change.next {
                bind_source(
                    tx,
                    campaign,
                    self.account,
                    self.character,
                    change.previous.as_ref(),
                    next,
                )
                .await?;
            }
            let revision: i32 = sqlx::query_scalar(
                "UPDATE grimoria.character_sheets SET state=jsonb_set(state,'{effects}',$3),
                        revision=revision+1, updated_at=clock_timestamp()
                 WHERE campaign_id=$1 AND character_id=$2 RETURNING revision",
            )
            .bind(campaign)
            .bind(self.character)
            .bind(DbJson(&self.effects.0))
            .fetch_one(&mut **tx)
            .await?;
            let event_id = record_event(
                tx,
                campaign,
                actor,
                GameEvent {
                    kind: change.kind,
                    session_id: Some(session),
                    character_id: Some(self.character),
                    command_id,
                    before: json!(change.previous.as_ref().map(Effect::event_snapshot)),
                    after: json!(change.next.as_ref().map(Effect::event_snapshot)),
                    disclosure: None,
                },
            )
            .await?;
            append_history(
                tx,
                campaign,
                self.character,
                revision,
                actor.account_id,
                change.kind,
                json!({"before":change.previous,"after":change.next,"gameEventId":event_id}),
            )
            .await?;
        }
        if !changes.is_empty() {
            changed_for_character(tx, campaign, self.account, "character.sheet_changed").await?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn condition_editions_preserve_the_distinct_stunned_movement_rule() {
        for (edition, speed) in [("2014", 0.0), ("2024", 30.0)] {
            let effects = Effects::read(Some(&json!([{
                "id":Uuid::new_v4(),"operational":true,"reference":{
                    "packId":format!("official.phb-{edition}"),"packVersion":"1.3.0",
                    "entryId":format!("condition.phb-{edition}.condition-stunned"),"revision":1
                },
            }])))
            .unwrap();
            assert!(effects.tags().no_actions);
            let statistics = effects.statistics(Some(16), Some(30)).unwrap();
            assert_eq!(statistics.values["movement.walk"].value, speed);
        }
    }
}
