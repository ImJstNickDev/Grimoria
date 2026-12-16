//! The encounter and the character sheet share effect records and history.

use grimoria_compendium::builder::DerivedValue;

pub(crate) use super::lifecycle::AdditionalActionChoice;
use super::{declarative::StackKey, *};
use crate::platform::game::effects::timing::{Boundary, Duration};

pub(crate) const EFFECT_ACTION_SPEND_PREFIX: &str = "effect-action-source:";

pub(crate) struct AdditionalActionGrant {
    pub(crate) pool: String,
    pub(crate) spend_key: String,
    pub(crate) choices: Vec<AdditionalActionChoice>,
}

#[derive(Default)]
pub(crate) struct Tags {
    pub(crate) no_actions: bool,
    pub(crate) no_movement: bool,
    pub(crate) haste: Option<Edition>,
    pub(crate) slow: bool,
    pub(crate) prone: bool,
    pub(crate) revised_incapacitated: bool,
    pub(crate) additional_actions: Vec<AdditionalActionGrant>,
}

impl Tags {
    pub(crate) fn additional_action(&self, pool: &str) -> Option<&AdditionalActionGrant> {
        self.additional_actions
            .iter()
            .find(|action| action.pool == pool)
    }

    pub(crate) fn action_choices(&self, pool: &str) -> Option<&[AdditionalActionChoice]> {
        use AdditionalActionChoice::{
            AttackOnce, Dash, Disengage, Hide, UseObject, Utilize, WeaponAttackOnce,
        };
        match (pool, self.haste) {
            ("haste", Some(Edition::Classic)) => {
                Some(&[WeaponAttackOnce, Dash, Disengage, Hide, UseObject])
            }
            ("haste", Some(Edition::Revised)) => {
                Some(&[AttackOnce, Dash, Disengage, Hide, Utilize])
            }
            _ => self
                .additional_action(pool)
                .map(|action| action.choices.as_slice()),
        }
    }
}

pub(crate) struct Effects(Vec<Effect>);

use grimoria_compendium::rules::timed_items::CleansableCondition;

pub(crate) enum Edit {
    Apply(Value),
    ApplyTimed(Value, Duration),
    ApplyTypedHit(EntryRef, Uuid, typed_hit::Consequence, Duration),
    Correct(Uuid, Value),
    Anchor(Uuid, Duration),
    Resume(Uuid, Uuid, Uuid, Option<Uuid>),
    End(Uuid),
    Cleanse(Uuid, BTreeSet<CleansableCondition>),
}

fn cleansable_condition(effect: &Effect) -> Option<CleansableCondition> {
    if effect.item_curse.is_some()
        || effect.item_control.is_some()
        || effect.exhaustion.is_some()
        || effect.timed_item.is_some()
        || effect.definition.is_some()
        || !effect.declared_modifiers.is_empty()
        || effect.suppression_source
        || effect
            .lifecycle
            .as_ref()
            .is_some_and(|rule| !rule.condition_only())
    {
        return None;
    }
    match effect.rule()?.condition()? {
        Condition::Blinded => Some(CleansableCondition::Blinded),
        Condition::Charmed => Some(CleansableCondition::Charmed),
        Condition::Deafened => Some(CleansableCondition::Deafened),
        Condition::Poisoned => Some(CleansableCondition::Poisoned),
        _ => None,
    }
}

impl Edit {
    pub(crate) fn applies_new_effect(&self) -> bool {
        matches!(
            self,
            Self::Apply(_) | Self::ApplyTimed(..) | Self::ApplyTypedHit(..)
        )
    }
}

pub(crate) struct Change {
    kind: &'static str,
    previous: Option<Effect>,
    next: Option<Effect>,
}

impl Change {
    fn ended(&self) -> Option<&Effect> {
        if matches!(
            self.kind,
            "character.effect_ended" | "character.effect_expired"
        ) {
            self.previous.as_ref()
        } else {
            None
        }
    }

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

    pub(in crate::platform) fn suppressors(&self) -> impl Iterator<Item = Uuid> + '_ {
        self.0
            .iter()
            .flat_map(|effect| effect.suppressed_by.iter().copied())
    }

    pub(in crate::platform) fn release_suppression(&mut self, source: Uuid) -> bool {
        self.0.iter_mut().fold(false, |released, effect| {
            effect.suppressed_by.remove(&source) || released
        })
    }

    pub(in crate::platform) fn set_suppression(
        &mut self,
        id: Uuid,
        source: &suppression::Source,
        origin: Option<suppression::Origin>,
        intersection: suppression::Intersection,
        enabled: bool,
    ) -> Result<bool> {
        let effect = self
            .0
            .iter_mut()
            .find(|row| row.id == id)
            .ok_or_else(Problem::missing)?;
        suppression::set_effect(effect, source, origin, intersection, enabled)
    }

    pub(crate) fn value(&self) -> Value {
        json!(self.0)
    }

    pub(in crate::platform) fn attack_conditions(&self) -> attacks::Conditions {
        attacks::Conditions::from_effects(&self.0)
    }

    pub(in crate::platform) fn blinded(&self) -> bool {
        self.0
            .iter()
            .filter_map(Effect::rule)
            .filter_map(QualifiedRule::condition)
            .any(|condition| condition == Condition::Blinded)
    }

    pub(in crate::platform) fn condition_modes(&self, key: &str) -> (bool, bool) {
        super::condition_modes(&self.0, key)
    }

    pub(in crate::platform) fn operational_entry_active(
        &self,
        release: Uuid,
        entry_id: &str,
        revision: i32,
    ) -> Option<bool> {
        let mut observed = None;
        for effect in &self.0 {
            if effect.operational
                && effect.source_release_id == Some(release)
                && effect.reference.as_ref().is_some_and(|reference| {
                    reference.entry_id == entry_id && reference.revision == revision
                })
            {
                if !effect.suppressed() {
                    return Some(true);
                }
                observed = Some(false);
            }
        }
        observed
    }

    pub(in crate::platform) fn pinned_grappled_condition(
        &self,
        id: Uuid,
        release: Uuid,
        expected: &EntryRef,
    ) -> bool {
        self.0.iter().find(|row| row.id == id).is_some_and(|row| {
            row.reference.as_ref() == Some(expected)
                && row.source_release_id.is_none_or(|source| source == release)
                && row.rule().and_then(QualifiedRule::condition) == Some(Condition::Grappled)
        })
    }

    pub(in crate::platform) fn condition_code(&self, id: Uuid) -> Option<String> {
        let condition = self
            .0
            .iter()
            .find(|effect| effect.id == id)?
            .rule()?
            .condition()?;
        json!(condition).as_str().map(str::to_owned)
    }

    pub(crate) fn duration(&self, effect: Uuid) -> Option<&Duration> {
        self.0
            .iter()
            .find(|row| row.id == effect)?
            .duration
            .as_ref()
    }

    pub(super) fn set_item_cast_duration(
        &mut self,
        id: Uuid,
        duration: Duration,
        kind: &'static str,
    ) -> Option<Change> {
        let effect = self.0.iter_mut().find(|row| row.id == id)?;
        let previous = effect.clone();
        effect.duration = Some(duration);
        Some(Change {
            kind,
            previous: Some(previous),
            next: Some(effect.clone()),
        })
    }

    pub(in crate::platform) async fn attach_cast(
        &mut self,
        tx: &mut Tx<'_>,
        request: CatalogEffect<'_>,
        has_form: bool,
        cast_outcome_attested: bool,
    ) -> Result<()> {
        let effect = exact_effect(tx, request, has_form, None, cast_outcome_attested).await?;
        if effect
            .lifecycle
            .as_ref()
            .is_some_and(lifecycle::Lifecycle::requires_unarmored)
        {
            return Err(Problem::conflict(
                "L’armatura indossata dalla creatura richiede una decisione al tavolo.",
            ));
        }
        if effect
            .lifecycle
            .as_ref()
            .is_some_and(lifecycle::Lifecycle::has_next_general_save_bonus)
        {
            return Err(Problem::conflict(
                "Registra al tavolo i dadi monouso dei tiri salvezza di questa creatura.",
            ));
        }
        self.0.push(effect);
        Ok(())
    }

    pub(in crate::platform) fn suppress_recorded_spells(
        &mut self,
        source: Uuid,
        profile: suppression::Profile,
    ) {
        for effect in &mut self.0 {
            suppression::link_recorded_spell(effect, source, profile);
        }
    }

    pub(in crate::platform) fn record_spell_origin(
        &mut self,
        instance: Uuid,
        origin: Option<suppression::Origin>,
        presence: std::collections::BTreeMap<Uuid, suppression::Profile>,
    ) -> Result<()> {
        let effect = self
            .0
            .iter_mut()
            .find(|effect| effect.id == instance)
            .ok_or_else(Problem::missing)?;
        effect.cast_origin = origin;
        for (source, profile) in presence {
            suppression::link_recorded_spell(effect, source, profile);
        }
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
                effect.duration = Some(Duration::unanchored_participant(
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
            if let Some(condition) = rule.condition() {
                tags.no_actions |= condition.prevents_actions();
                tags.no_movement |= condition.blocks_movement();
                tags.prone |= condition == Condition::Prone;
            }
            match rule {
                QualifiedRule::Stunned2014 => {
                    tags.no_actions = true;
                    tags.no_movement = true;
                }
                QualifiedRule::Incapacitated2024(_) => tags.revised_incapacitated = true,
                QualifiedRule::Slow => tags.slow = true,
                _ => {}
            }
        }
        if self
            .0
            .iter()
            .any(|effect| !effect.suppressed() && effect.restrict_movement_and_actions)
        {
            tags.no_actions = true;
            tags.no_movement = true;
        }
        let mut sources = BTreeSet::new();
        for effect in self
            .0
            .iter()
            .filter(|effect| effect.operational && !effect.suppressed())
        {
            let (Some(key), Some(reference)) = (effect.stack_key(), &effect.reference) else {
                continue;
            };
            let is_haste_group = key == StackKey::Qualified(QualifiedRule::Haste);
            if (!is_haste_group && !matches!(key, StackKey::Composed { .. }))
                || !sources.insert(key)
            {
                continue;
            }
            if effect.rule() == Some(QualifiedRule::Haste) {
                tags.haste = Some(if reference.pack_id == "official.phb-2014" {
                    Edition::Classic
                } else {
                    Edition::Revised
                });
            } else if let Some(action) = effect
                .lifecycle
                .as_ref()
                .and_then(|rule| rule.additional_action.as_ref())
            {
                let spend_key = if is_haste_group {
                    "haste".to_owned()
                } else {
                    format!(
                        "{EFFECT_ACTION_SPEND_PREFIX}{}@{}",
                        reference.entry_id, reference.pack_id
                    )
                };
                tags.additional_actions.push(AdditionalActionGrant {
                    pool: format!("effect-action:{}", effect.id),
                    spend_key,
                    choices: action.choices.clone(),
                });
            }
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
        at_boundary: bool,
    ) -> Result<()> {
        lifecycle::on_end(
            tx,
            campaign,
            character,
            &mut self.0,
            changes.iter().filter_map(Change::ended).collect(),
            at_boundary,
        )
        .await?;
        Ok(())
    }

    pub(crate) fn end_on_damage_creature(&mut self, duration: &Duration) -> usize {
        let (ended, mut kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.0)
            .into_iter()
            .partition(Effect::ends_on_damage);
        kept.extend(
            ended
                .iter()
                .filter_map(|effect| lifecycle::consequence(effect, duration.clone())),
        );
        self.0 = kept;
        ended.len()
    }

    pub(crate) fn on_ended_creature(&mut self, changes: &[Change], duration: &Duration) {
        self.0.extend(
            changes
                .iter()
                .filter_map(Change::ended)
                .filter_map(|ended| lifecycle::consequence(ended, duration.clone())),
        );
    }

    pub(crate) fn statistics(
        &self,
        armor: Option<u32>,
        movement: impl IntoIterator<Item = (&'static str, f64)>,
    ) -> Result<RuntimeStatistics> {
        let mut statistics = RuntimeStatistics::default();
        let armor = armor.map(|value| ("armor.class", f64::from(value)));
        for (key, value) in armor.into_iter().chain(movement) {
            statistics.values.insert(
                key.to_owned(),
                DerivedValue {
                    base: value,
                    value,
                    unit: key.starts_with("movement.").then(|| "feet".to_owned()),
                    contributions: Vec::new(),
                    override_value: None,
                },
            );
        }
        apply_statistics(&mut statistics, &json!({"effects":self.0}), &[])?;
        Ok(statistics)
    }

    pub(crate) async fn creature_references(
        &self,
        tx: &mut Tx<'_>,
        campaign: Uuid,
        account: Uuid,
    ) -> Result<Vec<SheetReference>> {
        let sources: Vec<_> = self
            .0
            .iter()
            .filter_map(|effect| Some((effect.reference.as_ref()?, effect.source_release_id)))
            .collect();
        if sources.is_empty() {
            return Ok(Vec::new());
        }
        let packs: Vec<_> = sources
            .iter()
            .map(|(entry, _)| entry.pack_id.as_str())
            .collect();
        let versions: Vec<_> = sources
            .iter()
            .map(|(entry, _)| entry.pack_version.as_str())
            .collect();
        let entries: Vec<_> = sources
            .iter()
            .map(|(entry, _)| entry.entry_id.as_str())
            .collect();
        let revisions: Vec<_> = sources.iter().map(|(entry, _)| entry.revision).collect();
        let releases: Vec<_> = sources.iter().map(|(_, release)| *release).collect();
        Ok(sqlx::query_as(
            "SELECT DISTINCT e.pack_id,e.version AS pack_version,e.entry_id,e.release_id,e.revision,e.kind,e.source_name,
                    n.summary->>'name' AS name,NULL::text AS proficiency_category,NULL::jsonb AS equipment_data,
                    NULL::int AS spell_level,NULL::text AS casting_ability,false AS casting_pact,
                    NULL::jsonb AS species_movement,NULL::text[] AS species_sizes,NULL::text[] AS class_saves,
                    NULL::jsonb AS unattuned_item_charges,NULL::text AS resource_full_recovery
             FROM unnest($3::text[],$4::text[],$5::text[],$6::int[],$7::uuid[])
                AS source(pack_id,version,entry_id,revision,release_id)
             JOIN grimoria.catalog_entry_details e USING(pack_id,version,entry_id,revision)
             JOIN grimoria.catalog_releases r ON r.id=e.release_id
             CROSS JOIN LATERAL grimoria.catalog_localized_entry(e.release_id,e.entry_id,
                COALESCE((SELECT language FROM grimoria.catalog_language_preferences WHERE account_id=$2),'it')) n
             WHERE (r.campaign_id IS NULL OR r.campaign_id=$1)
               AND grimoria.catalog_entry_visible($1,$2,true,e.release_id,e.entry_id,e.visibility)
               AND (source.release_id=e.release_id OR (source.release_id IS NULL AND EXISTS (
                 SELECT FROM grimoria.campaign_catalog_entries p
                 WHERE p.campaign_id=$1 AND (p.release_id,p.entry_id)=(e.release_id,e.entry_id)
               )))",
        ).bind(campaign).bind(account).bind(packs).bind(versions).bind(entries)
            .bind(revisions).bind(releases).fetch_all(&mut **tx).await?)
    }

    pub(crate) fn projection(&self, pins: &[SheetReference], dm: bool) -> Vec<Value> {
        let mut rules = BTreeSet::new();
        self.0
            .iter()
            .map(|row| {
                let mut view = row.view(pins, &mut rules, dm);
                if dm {
                    view["suppressible"] = json!(
                        row.operational && row.exhaustion.is_none() && !row.suppression_source
                    );
                    view["suppressingSources"] = json!(row.suppressed_by);
                    if row.antimagic_area_immune {
                        view["antimagicAreaImmune"] = json!(true);
                    }
                    if !view["condition"].is_null() {
                        view["cleansableCondition"] = json!(cleansable_condition(row));
                    }
                }
                view
            })
            .collect()
    }

    pub(crate) fn names(&self) -> Vec<String> {
        self.0
            .iter()
            .filter(|row| !row.suppressed())
            .map(|row| row.title(None))
            .collect()
    }

    fn apply_declared(&mut self, input: Value, duration: Option<Duration>) -> Result<Change> {
        let mut effect = declared(input, Uuid::new_v4())?;
        effect.duration = duration;
        self.0.push(effect.clone());
        Ok(Change {
            kind: "character.effect_applied",
            previous: None,
            next: Some(effect),
        })
    }

    pub(crate) fn edit(&mut self, edit: Edit) -> Result<Change> {
        let affected = match edit {
            Edit::Apply(input) => return self.apply_declared(input, None),
            Edit::ApplyTimed(input, duration) => return self.apply_declared(input, Some(duration)),
            Edit::ApplyTypedHit(source, release, consequence, duration) => {
                let effect = typed_hit::effect(source, release, consequence, duration)?;
                self.0.push(effect.clone());
                return Ok(Change {
                    kind: "character.effect_applied",
                    previous: None,
                    next: Some(effect),
                });
            }
            Edit::Correct(id, _)
            | Edit::Anchor(id, _)
            | Edit::Resume(id, ..)
            | Edit::End(id)
            | Edit::Cleanse(id, _) => id,
        };
        let index = self
            .0
            .iter()
            .position(|row| row.id == affected)
            .ok_or_else(Problem::missing)?;
        let current = &mut self.0[index];
        item_curse::protect(current)?;
        current.protect_summon_resistance()?;
        if let Edit::Cleanse(_, conditions) = &edit
            && !cleansable_condition(current)
                .is_some_and(|condition| conditions.contains(&condition))
        {
            return Err(Problem::conflict(
                "Questa condizione non può essere rimossa dalla proprietà selezionata.",
            ));
        }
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
                if current.suppressed() && after.reference != current.reference {
                    return Err(Problem::conflict(
                        "Rimuovi la soppressione prima di sostituire la fonte dell’effetto.",
                    ));
                }
                after.suppressed_by = current.suppressed_by.clone();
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
            Edit::End(_) | Edit::Cleanse(..) => {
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
            Edit::Apply(_) | Edit::ApplyTimed(..) | Edit::ApplyTypedHit(..) => unreachable!(),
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
        let changes_definition = matches!(
            edit,
            Edit::Apply(_) | Edit::ApplyTimed(..) | Edit::Correct(..)
        );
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
            applied.source_release_id = next.source_release_id;
            applied.lifecycle = next.lifecycle.clone();
            applied.physical_bonus_nonce = next.physical_bonus_nonce;
            applied.suppression_source = next.suppression_source;
            applied.antimagic_area_immune = next.antimagic_area_immune;
            applied.cast_origin = next.cast_origin;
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

#[derive(Clone, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform) struct EffectSave {
    pub(in crate::platform) effect_id: Uuid,
    reference: EntryRef,
    release: Option<Uuid>,
    pub(in crate::platform) ability: grimoria_compendium::builder::Ability,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(in crate::platform) window: Option<Uuid>,
}

impl Effects {
    pub(in crate::platform) fn save_for(&self, id: Uuid) -> Option<EffectSave> {
        let effect = self
            .0
            .iter()
            .find(|effect| effect.id == id && !effect.suppressed())?;
        Some(EffectSave {
            effect_id: id,
            reference: effect.reference.clone()?,
            release: effect.source_release_id,
            ability: effect.lifecycle.as_ref()?.end_on_save?.ability,
            window: None,
        })
    }

    pub(in crate::platform) fn turn_saves(&self) -> impl Iterator<Item = EffectSave> + '_ {
        self.0.iter().filter_map(|effect| self.save_for(effect.id))
    }
}

pub(in crate::platform) async fn prepare_effect_save(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    id: Uuid,
    expected_window: Option<Uuid>,
) -> Result<EffectSave> {
    let target = sheets(tx, campaign, &[character], false, None)
        .await?
        .pop()
        .filter(|target| target.playable)
        .ok_or_else(Problem::missing)?;
    let mut link = target.effects.save_for(id).ok_or_else(stale_effect_save)?;
    link.window = crate::platform::combat::effect_saves::claim(
        tx,
        campaign,
        character,
        &link,
        expected_window,
    )
    .await?;
    Ok(link)
}

pub(in crate::platform) fn stale_effect_save() -> Problem {
    Problem::conflict("L’effetto o la sessione del tiro salvezza è cambiato.")
}

pub(in crate::platform) struct EffectSaveResult<'a> {
    pub campaign: Uuid,
    pub character: Uuid,
    pub session: Uuid,
    pub command: Uuid,
    pub linked: &'a EffectSave,
    pub success: bool,
}

pub(in crate::platform) async fn resolve_effect_save(
    tx: &mut Tx<'_>,
    actor: &GameActor,
    result: EffectSaveResult<'_>,
) -> Result<()> {
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    // The roll update already holds the character row FOR SHARE.
    let mut target = sheets_with_lock(
        tx,
        result.campaign,
        &[result.character],
        None,
        "FOR UPDATE OF s",
    )
    .await?
    .pop()
    .filter(|target| target.playable)
    .ok_or_else(stale_effect_save)?;
    let mut expected = result.linked.clone();
    expected.window = None;
    if target.effects.save_for(result.linked.effect_id).as_ref() != Some(&expected) {
        return Err(stale_effect_save());
    }
    if let Some(window) = result.linked.window {
        crate::platform::combat::effect_saves::consume_character(
            tx,
            result.campaign,
            result.character,
            window,
        )
        .await?;
    }
    if result.success {
        let change = target
            .effects
            .apply_edit(
                tx,
                result.campaign,
                Some(result.character),
                Edit::End(result.linked.effect_id),
            )
            .await?;
        target
            .persist(
                tx,
                result.campaign,
                result.session,
                actor,
                Some(result.command),
                &change,
            )
            .await?;
        if target.effects.breaks_concentration()
            && let Some(id) = concentration::current(tx, result.campaign, result.character).await?
        {
            concentration::finish(
                tx,
                actor,
                concentration::End {
                    campaign: result.campaign,
                    character: result.character,
                    id,
                    session: Some(result.session),
                    command: result.command,
                    reason: "incapacitated",
                    bump_caster: false,
                },
            )
            .await?;
        }
    }
    Ok(())
}

pub(super) fn declared(mut input: Value, id: Uuid) -> Result<Effect> {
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
    let lock = if write {
        "FOR UPDATE OF c, s"
    } else {
        "FOR SHARE OF c, s"
    };
    sheets_with_lock(tx, campaign, characters, encounter_filter, lock).await
}

async fn sheets_with_lock(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    characters: &[Uuid],
    encounter_filter: Option<Uuid>,
    lock: &'static str,
) -> Result<Vec<SheetEffects>> {
    if characters.is_empty() {
        return Ok(Vec::new());
    }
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
        let mut state: Option<Value> = if changes.is_empty() {
            None
        } else {
            sqlx::query_scalar(
                "SELECT state FROM grimoria.character_sheets
                 WHERE campaign_id=$1 AND character_id=$2 AND state ? 'transformation'",
            )
            .bind(campaign)
            .bind(self.character)
            .fetch_optional(&mut **tx)
            .await?
        };
        let rows = json!(self.effects.0);
        if let Some(state) = &mut state {
            if let Some(form) =
                super::super::transformation::Active::read(state.get("transformation"))?
                && changes.iter().any(|change| {
                    change.kind == "character.effect_corrected"
                        && change
                            .previous
                            .as_ref()
                            .is_some_and(|effect| form.belongs_to(effect.id))
                })
            {
                return Err(Problem::conflict(
                    "Termina la forma prima di modificare il suo effetto.",
                ));
            }
            state["effects"] = rows.clone();
            let incapacitated = concentration_incapacitated(state)?;
            super::super::transformation::reconcile_effects(state, incapacitated)?;
        }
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
                "UPDATE grimoria.character_sheets SET state=COALESCE($4,jsonb_set(state,'{effects}',$3)),
                        revision=revision+1, updated_at=clock_timestamp()
                 WHERE campaign_id=$1 AND character_id=$2 RETURNING revision",
            )
            .bind(campaign)
            .bind(self.character)
            .bind(&rows)
            .bind(&state)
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
    fn declared_homebrew_turn_effect_shares_one_budget_and_one_speed_factor() {
        let first = Uuid::new_v4();
        let second = Uuid::new_v4();
        let source = |id| {
            json!({
                "id":id,"operational":true,"sourceReleaseId":Uuid::nil(),"reference":{
                    "packId":"homebrew.windstone","packVersion":"1.0.0",
                    "entryId":"spell.windstone.courier-step","revision":1
                },"definition":{
                    "version":1,"trigger":"effectApplied","contributions":[{
                        "stat":"movement.all","operation":"multiplyPercent","value":{"op":"constant","value":150}
                    }]
                },"lifecycle":{"version":1,"additionalAction":{"choices":["dodge","dash"]}}
            })
        };
        let mut updated = source(second);
        updated["reference"]["packVersion"] = json!("1.1.0");
        updated["reference"]["revision"] = json!(2);
        let effect_rows = json!([source(first), updated]);
        let mut effects = Effects::read(Some(&effect_rows)).unwrap();
        let statistic = |effects: &Effects| {
            let result = effects
                .statistics(None, [("movement.walk", 30.0), ("movement.fly", 40.0)])
                .unwrap();
            assert!(!result.values.contains_key("movement.swim"));
            (
                result.values["movement.walk"].value,
                result.values["movement.fly"].value,
            )
        };
        assert_eq!(statistic(&effects), (45.0, 60.0));
        let before = effects.tags();
        assert_eq!(before.additional_actions.len(), 1);
        assert!(before.haste.is_none());
        assert_eq!(
            before.additional_actions[0].pool,
            format!("effect-action:{first}")
        );
        effects.edit(Edit::End(first)).unwrap();
        let surviving = effects.tags();
        assert_eq!(surviving.additional_actions.len(), 1);
        assert_eq!(
            surviving.additional_actions[0].pool,
            format!("effect-action:{second}")
        );
        assert_eq!(
            surviving.additional_actions[0].spend_key,
            before.additional_actions[0].spend_key
        );
        assert_eq!(statistic(&effects), (45.0, 60.0));
        effects.edit(Edit::End(second)).unwrap();
        assert_eq!(statistic(&effects), (30.0, 40.0));
        assert!(effects.tags().additional_actions.is_empty());

        let mut suppressed = source(second);
        suppressed["suppressedBy"] = json!([Uuid::new_v4()]);
        let suppressed = Effects::read(Some(&json!([suppressed]))).unwrap();
        assert_eq!(statistic(&suppressed), (30.0, 40.0));
        assert!(suppressed.tags().additional_actions.is_empty());
    }

    #[test]
    fn revised_haste_effects_share_one_bonus_and_restored_speed() {
        let current = Uuid::new_v4();
        let legacy = Uuid::new_v4();
        let source = |id, version, revision| {
            json!({"id":id,"operational":true,"reference":{
                "packId":"official.phb-2024","packVersion":version,
                "entryId":"spell.phb-2024.n-3-haste","revision":revision
            }})
        };
        let old = source(legacy, "1.6.0-alpha.10.consolidated.1", 14);
        let prior = source(current, "1.6.0-alpha.11.consolidated.1", 15);
        let alpha12 = source(current, "1.6.0-alpha.12.consolidated.1", 16);
        let mut alpha13 = source(legacy, "1.6.0-alpha.13.consolidated.1", 17);
        alpha13["lifecycle"] = json!({"version":1,"additionalAction":{"choices":["dash"]}});
        alpha13["definition"] = json!({"version":1,"trigger":"effectApplied","contributions":[
            {"stat":"movement.all","operation":"multiplyPercent","value":{"op":"constant","value":200}},
            {"stat":"armor.class","operation":"add","value":{"op":"constant","value":2}}
        ]});
        for (pair, first, second) in [
            (json!([old, prior]), legacy, current),
            (json!([prior, old]), current, legacy),
            (json!([old, alpha12]), legacy, current),
            (json!([alpha12, old]), current, legacy),
            (json!([alpha12, alpha13]), current, legacy),
            (json!([alpha13, alpha12]), legacy, current),
        ] {
            let mut effects = Effects::read(Some(&pair)).unwrap();
            for id in [first, second] {
                let statistics = effects
                    .statistics(Some(16), [("movement.walk", 30.0)])
                    .unwrap();
                assert_eq!(statistics.values["armor.class"].value, 18.0);
                assert_eq!(statistics.values["movement.walk"].value, 60.0);
                let tags = effects.tags();
                assert_eq!(tags.haste, Some(Edition::Revised));
                assert!(tags.additional_actions.is_empty());
                assert_eq!(effects.condition_modes("saving-throw.dex"), (true, false));
                effects.edit(Edit::End(id)).unwrap();
            }
            let statistics = effects
                .statistics(Some(16), [("movement.walk", 30.0)])
                .unwrap();
            assert_eq!(statistics.values["armor.class"].value, 16.0);
            assert_eq!(statistics.values["movement.walk"].value, 30.0);
            assert!(effects.tags().haste.is_none());
            assert_eq!(effects.condition_modes("saving-throw.dex"), (false, false));
        }
    }

    #[test]
    fn a_shared_condition_does_not_merge_independent_composed_benefits() {
        let prone = json!({"id":Uuid::new_v4(),"operational":true,"condition":"prone","reference":{
            "packId":"official.phb-2024","packVersion":"1.3.0",
            "entryId":"condition.phb-2024.condition-prone","revision":1
        }});
        let effect = |entry| {
            json!({"id":Uuid::new_v4(),"operational":true,"reference":{
            "packId":"homebrew.windstone","packVersion":"1.0.0","entryId":entry,"revision":1
        },"definition":{"version":1,"trigger":"effectApplied","contributions":[
            {"stat":"movement.all","operation":"multiplyPercent","value":{"op":"constant","value":150}}
        ]},"lifecycle":{"version":1,"condition":{"kind":"prone","edition":"2024"},
            "additionalAction":{"choices":["dodge"]}}})
        };
        let first = "spell.windstone.practice-one";
        let second = "spell.windstone.practice-two";
        let rows = json!([prone, effect(first), effect(first), effect(second)]);
        let effects = Effects::read(Some(&rows)).unwrap();
        let tags = effects.tags();
        assert!(tags.prone);
        assert_eq!(tags.additional_actions.len(), 2);
        assert_ne!(
            tags.additional_actions[0].spend_key,
            tags.additional_actions[1].spend_key
        );
        let values = effects
            .statistics(None, [("movement.walk", 40.0)])
            .unwrap()
            .values;
        assert_eq!(values["movement.walk"].value, 90.0);
    }

    #[test]
    fn qualified_and_composed_haste_share_the_benefit_without_admitting_foreign_owners() {
        let old_id = Uuid::new_v4();
        let new_id = Uuid::new_v4();
        let legacy = json!({"id":old_id,"operational":true,"reference":{
            "packId":"official.phb-2014","packVersion":"1.6.0-alpha.13.consolidated.1",
            "entryId":"spell.phb-2014.n-3-haste","revision":14
        }});
        let declared = json!({"id":new_id,"operational":true,"reference":{
            "packId":"official.phb-2024","packVersion":"2.0.0-test.1",
            "entryId":"spell.phb-2024.n-3-haste","revision":29
        },"definition":{"version":1,"trigger":"effectApplied","contributions":[
            {"stat":"movement.all","operation":"multiplyPercent","value":{"op":"constant","value":200}},
            {"stat":"armor.class","operation":"add","value":{"op":"constant","value":2}}
        ]},"lifecycle":{"version":1,"additionalAction":{"choices":["attackOnce","dash","disengage","hide","utilize"]},
            "savingThrowAdvantages":["dex"]}});
        for (pair, first_is_legacy) in [
            (json!([legacy, declared]), true),
            (json!([declared, legacy]), false),
        ] {
            let mut effects = Effects::read(Some(&pair)).unwrap();
            for is_legacy in [first_is_legacy, !first_is_legacy] {
                let tags = effects.tags();
                if is_legacy {
                    assert_eq!(tags.haste, Some(Edition::Classic));
                    assert!(tags.additional_actions.is_empty());
                } else {
                    assert!(tags.haste.is_none());
                    assert_eq!(tags.additional_actions.len(), 1);
                    assert_eq!(tags.additional_actions[0].spend_key, "haste");
                    assert_eq!(tags.additional_actions[0].choices[0].key(), "attackOnce");
                }
                let stats = effects
                    .statistics(Some(16), [("movement.walk", 30.0)])
                    .unwrap();
                assert_eq!(stats.values["armor.class"].value, 18.0);
                assert_eq!(stats.values["movement.walk"].value, 60.0);
                assert_eq!(effects.condition_modes("saving-throw.dex"), (true, false));
                effects
                    .edit(Edit::End(if is_legacy { old_id } else { new_id }))
                    .unwrap();
            }
            let tags = effects.tags();
            assert!(tags.haste.is_none() && tags.additional_actions.is_empty());
        }
        let mut foreign = declared;
        foreign["reference"]["packId"] = json!("homebrew.windstone");
        let effects = Effects::read(Some(&json!([foreign, legacy]))).unwrap();
        let tags = effects.tags();
        assert_eq!(tags.haste, Some(Edition::Classic));
        assert_eq!(tags.additional_actions.len(), 1);
        assert_ne!(tags.additional_actions[0].spend_key, "haste");
    }

    #[test]
    fn exact_classic_haste_uses_its_edition_without_applying_revised_incapacitation() {
        let id = Uuid::new_v4();
        let next = Uuid::new_v4();
        let active = json!({
            "id":id,"operational":true,"reference":{
                "packId":"official.phb-2014","packVersion":"1.6.0-alpha.13.consolidated.1",
                "entryId":"spell.phb-2014.n-3-haste","revision":14
            },"lifecycle":{"version":1,"onEnd":{
                "kind":"restrictMovementAndActions","until":"endOfTargetNextTurn"
            }}
        });
        let revised = json!({"id":next,"operational":true,"reference":{
            "packId":"official.phb-2024","packVersion":"1.6.0-alpha.13.consolidated.1",
            "entryId":"spell.phb-2024.n-3-haste","revision":17
        }});
        let mut effects = Effects::read(Some(&json!([active, revised]))).unwrap();
        let tags = effects.tags();
        assert_eq!(tags.haste, Some(Edition::Classic));
        assert_eq!(
            tags.action_choices("haste").unwrap()[0].key(),
            "weaponAttackOnce"
        );
        let ended = effects.edit(Edit::End(id)).unwrap();
        assert_eq!(effects.tags().haste, Some(Edition::Revised));
        effects.edit(Edit::End(next)).unwrap();
        let duration = Duration::new(
            Uuid::new_v4(),
            Uuid::new_v4(),
            None,
            timing::Anchor::TurnEnd,
            1,
        );
        effects.on_ended_creature(&[ended], &duration);
        let tags = effects.tags();
        assert!(tags.no_movement && tags.no_actions);
        assert!(!tags.revised_incapacitated);
        assert!(tags.haste.is_none());

        let mut unavailable = active;
        unavailable["reference"]["revision"] = json!(15);
        assert!(
            Effects::read(Some(&json!([unavailable])))
                .unwrap()
                .tags()
                .haste
                .is_none()
        );
    }

    #[test]
    fn revised_haste_keeps_its_end_consequence_until_the_next_target_turn_ends() {
        let id = Uuid::new_v4();
        let participant = Uuid::new_v4();
        let encounter = Uuid::new_v4();
        let duration = Duration::new(encounter, participant, None, timing::Anchor::TurnEnd, 1)
            .after_current_end();
        let mut effects = Effects::read(Some(&json!([{
            "id":id,"operational":true,"reference":{
                "packId":"official.phb-2024","packVersion":"1.6.0-alpha.13.consolidated.1",
                "entryId":"spell.phb-2024.n-3-haste","revision":17
            },"lifecycle":{"version":1,"onEnd":{
                "kind":"incapacitatedAndZeroSpeed","until":"endOfTargetNextTurn"
            }}
        }])))
        .unwrap();
        let ended = effects.edit(Edit::End(id)).unwrap();
        effects.on_ended_creature(&[ended], &duration);
        let stats = effects
            .statistics(Some(16), [("movement.walk", 30.0)])
            .unwrap();
        assert_eq!(stats.values["armor.class"].value, 16.0);
        assert_eq!(stats.values["movement.walk"].value, 0.0);
        assert!(effects.tags().haste.is_none());
        assert!(effects.tags().no_actions);
        assert!(effects.breaks_concentration());
        assert_eq!(effects.condition_modes("saving-throw.dex"), (false, false));

        let mut effects = Effects::read(Some(&effects.value())).unwrap();
        effects.boundary(encounter, &BTreeSet::from([participant]), Boundary::End);
        effects.boundary(encounter, &BTreeSet::from([Uuid::new_v4()]), Boundary::End);
        assert!(effects.tags().no_actions);
        effects.boundary(encounter, &BTreeSet::from([participant]), Boundary::Start);
        assert!(effects.tags().no_actions);
        effects.boundary(encounter, &BTreeSet::from([participant]), Boundary::End);
        assert!(!effects.tags().no_actions);
        let stats = effects
            .statistics(Some(16), [("movement.walk", 30.0)])
            .unwrap();
        assert_eq!(stats.values["movement.walk"].value, 30.0);
    }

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
            let statistics = effects
                .statistics(Some(16), [("movement.walk", 30.0)])
                .unwrap();
            assert_eq!(statistics.values["movement.walk"].value, speed);
        }
    }
}
