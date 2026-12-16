//! A confirmed cast can contribute an effect to several sheets. Il Dungeon
//! Master resolves the declared targets before applying each consequence.
use super::*;
use crate::platform::combat;
use crate::platform::game::{
    effects, inventory, membership_epoch, require_session, transformation,
};
use axum::extract::Query;
use grimoria_compendium::magic::Edition;

mod object_form;
mod reselection;
mod restoration;

pub(super) fn restores_reduction(data: &Value) -> bool {
    restoration::qualified(data)
}

const PATH: &str = "/api/v1/campaigns/{campaign}/magic/{cast}/effects";

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route(PATH, get(view).post(apply))
        .route(
            "/api/v1/campaigns/{campaign}/magic/{cast}/effects/forms",
            get(forms).post(reselection::apply),
        )
        .route(
            "/api/v1/campaigns/{campaign}/magic/{cast}/effects/object-form",
            get(object_form::forms).post(object_form::apply),
        )
}

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Outcome {
    AttackHit,
    FailedSave,
    Willing,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum EffectBoundary {
    StartOfCasterNextTurn,
    EndOfCasterNextTurn,
}

impl EffectBoundary {
    fn anchor(&self) -> effects::timing::Anchor {
        match self {
            Self::StartOfCasterNextTurn => effects::timing::Anchor::TurnStart,
            Self::EndOfCasterNextTurn => effects::timing::Anchor::TurnEnd,
        }
    }
}

#[derive(sqlx::FromRow)]
pub(super) struct Cast {
    pub(super) owner: Uuid,
    epoch: Uuid,
    joined: time::OffsetDateTime,
    pub(super) character_id: Uuid,
    pub(super) revision: i32,
    pub(super) status: String,
    target_use_outcome: Option<String>,
    pub(super) projectiles: bool,
    pub(super) result: Option<Value>,
    pub(super) selection: DbJson<Selection>,
    pub(super) preview: Value,
    suppression_contacts: Option<DbJson<effects::suppression::CastContacts>>,
    spell_data: Option<DbJson<Value>>,
    spell_edition: Option<String>,
    spell_release_id: Option<Uuid>,
    encounter_id: Option<Uuid>,
    turn_number: Option<i32>,
    whole_target_inside: bool,
    qualified_attack: bool,
    outcome: Option<DbJson<Outcome>>,
    effect_boundary: Option<DbJson<EffectBoundary>>,
    effect_rounds: Option<DbJson<u32>>,
    transformation: Option<DbJson<transformation::Definition>>,
}

pub(super) async fn read(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    cast: Uuid,
    session: Uuid,
) -> Result<Cast> {
    let row:Cast=sqlx::query_as("SELECT v.character_id,v.revision,v.status,v.target_use_outcome,v.projectiles_at IS NOT NULL AS projectiles,v.result,v.selection,v.preview,v.suppression_contacts,v.spell_release_id,v.encounter_id,v.turn_number,
            (e.entry#>'{data,effectLifecycle,wholeTargetInside}' IS NOT NULL) AS whole_target_inside,
            COALESCE(e.entry #> '{data,castTraits,attackRoll}' = 'true'::jsonb,false) AS qualified_attack,
            e.entry#>'{data,castEffectWindow,on}' AS outcome,
            e.entry#>'{data,castEffectWindow,until}' AS effect_boundary,
            e.entry#>'{data,castEffectWindow,rounds}' AS effect_rounds,
            e.entry#>'{data,transformation}' AS transformation,
            e.entry->'data' AS spell_data, e.edition AS spell_edition,
            v.membership_epoch AS epoch,c.account_id AS owner,m.joined_at AS joined
            FROM grimoria.magic_casts v JOIN grimoria.characters c ON c.id=v.character_id
            JOIN grimoria.memberships m ON (m.campaign_id,m.account_id)=(c.campaign_id,c.account_id)
            LEFT JOIN grimoria.catalog_entry_details e ON e.release_id=v.spell_release_id
                AND (e.pack_id,e.version,e.entry_id,e.revision::text)=(v.selection#>>'{spell,packId}',
                    v.selection#>>'{spell,packVersion}',v.selection#>>'{spell,entryId}',v.selection#>>'{spell,revision}')
            WHERE v.campaign_id=$1 AND v.id=$2 AND v.session_id=$3 AND c.status='active' AND m.revoked_at IS NULL
                AND NOT v.preview ? 'sentientCasting'")
        .bind(campaign).bind(cast).bind(session).fetch_optional(&mut **tx).await?.ok_or_else(Problem::missing)?;
    if membership_epoch(campaign, row.owner, row.joined) != row.epoch {
        return Err(Problem::missing());
    }
    Ok(row)
}

#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub(super) struct RecipientRow {
    pub(super) character_id: Uuid,
    pub(super) name: String,
    pub(super) revision: i32,
    applied: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    active_form: Option<DbJson<Value>>,
    #[serde(skip)]
    magic_zones: Option<DbJson<BTreeMap<Uuid, effects::suppression::Profile>>>,
    #[sqlx(default)]
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(super) antimagic_protected: bool,
    #[serde(skip)]
    pub(super) token: Uuid,
    #[serde(skip)]
    pub(super) manual_damage: bool,
}

impl Cast {
    pub(super) fn spell_definition(&self) -> Option<(&Value, Edition)> {
        let edition = match self.spell_edition.as_deref()? {
            "2014" => Edition::Classic,
            "2024" => Edition::Revised,
            _ => return None,
        };
        Some((&self.spell_data.as_ref()?.0, edition))
    }

    fn completion_boundary(&self) -> Option<(Uuid, i32)> {
        match self.preview.get("completionBoundary") {
            Some(value) => value["encounterId"]
                .as_str()
                .and_then(|id| id.parse().ok())
                .zip(
                    value["turnNumber"]
                        .as_i64()
                        .and_then(|number| i32::try_from(number).ok()),
                ),
            None => self.encounter_id.zip(self.turn_number),
        }
    }

    fn to_object(&self) -> Result<Option<transformation::object::Definition>> {
        self.spell_data
            .as_ref()
            .and_then(|row| row.get("creatureToObject"))
            .map(|raw| serde_json::from_value(raw.clone()).map_err(|_| Problem::internal()))
            .transpose()
    }

    fn object_save_succeeded(&self) -> bool {
        let metamagic = &self.preview["metamagicEffect"];
        if metamagic["save"] == "automaticSuccess"
            && metamagic["targets"]
                .as_array()
                .is_some_and(|targets| targets.contains(&json!(0)))
        {
            return true;
        }
        let Some(report) = self
            .result
            .as_ref()
            .and_then(|result| result["entries"].as_array())
            .and_then(|entries| {
                entries.iter().rev().find(|row| {
                    row["kind"] == "saveTotal"
                        && (row["targetIndex"].is_null() || row["targetIndex"] == 0)
                })
            })
        else {
            return false;
        };
        report["success"] == true
            || report["total"]
                .as_i64()
                .zip(self.preview["option"]["saveDc"].as_i64())
                .is_some_and(|(total, dc)| total >= dc)
    }

    fn expected_outcome(&self) -> Option<Outcome> {
        self.outcome.as_ref().map(|value| value.0).or_else(|| {
            let rule = &self.transformation.as_ref()?.0;
            if rule.requires_willing() {
                Some(Outcome::Willing)
            } else {
                rule.requires_save().then_some(Outcome::FailedSave)
            }
        })
    }

    pub(super) fn blocks_character(&self, character: Uuid) -> bool {
        self.suppression_contacts
            .as_ref()
            .is_some_and(|snapshot| snapshot.blocks_character(character))
    }

    pub(super) fn blocks_creature(&self, creature: Uuid) -> bool {
        self.suppression_contacts
            .as_ref()
            .is_some_and(|snapshot| snapshot.blocks_creature(creature))
    }

    fn spell_origin(&self) -> Option<effects::suppression::Origin> {
        self.suppression_contacts
            .as_ref()
            .map(|snapshot| snapshot.origin)
    }

    fn form_reselection(&self) -> Option<transformation::reselection::Rules> {
        self.transformation
            .as_ref()
            .and_then(|rule| rule.0.reselection())
    }

    async fn ongoing_spell_origin(
        &self,
        tx: &mut Tx<'_>,
        campaign: Uuid,
    ) -> Result<effects::suppression::Origin> {
        if let Some(origin) = self.spell_origin() {
            return Ok(origin);
        }
        let item = (self.selection.mode == Mode::Item)
            .then_some(self.selection.item_id)
            .flatten();
        effects::suppression::inventory_spell_origin(tx, campaign, self.character_id, item).await
    }

    pub(super) fn recipient_cap(&self) -> Option<usize> {
        let limit = self.preview.pointer("/option/targetLimit")?;
        if limit["kind"] != "recipients" {
            return None;
        }
        limit["maximum"].as_u64()?.try_into().ok()
    }

    fn removes_item_curses(&self) -> bool {
        self.spell_data
            .as_ref()
            .is_some_and(|data| effects::item_curse::removes(&self.selection.spell, &data.0))
    }

    fn restores_reduction(&self) -> bool {
        self.spell_data
            .as_ref()
            .is_some_and(|data| restores_reduction(&data.0))
    }

    pub(super) fn awaits_attack(&self) -> bool {
        self.spell_release_id.is_some()
            && self.status == "confirmed"
            && self.result.is_none()
            && !self.projectiles
            && (self
                .outcome
                .as_ref()
                .is_some_and(|outcome| outcome.0 == Outcome::AttackHit)
                || self.qualified_attack)
    }

    fn concentration_id(&self) -> Result<Option<Uuid>> {
        serde_json::from_value(self.preview["concentrationAfter"].clone())
            .map_err(|_| Problem::internal())
    }
    pub(super) fn legal_target(&self) -> bool {
        self.target_use_outcome
            .as_deref()
            .is_none_or(|outcome| outcome == "eligible")
    }

    async fn available(&self, tx: &mut Tx<'_>, campaign: Uuid) -> Result<bool> {
        if !self.legal_target()
            || self.spell_release_id.is_none()
            || self.preview.pointer("/option/appliesEffect") != Some(&Value::Bool(true))
                && !self.removes_item_curses()
                && !self.restores_reduction()
            || !matches!(self.status.as_str(), "confirmed" | "resolved")
            || self.selection.reaction_id.is_some()
        {
            return Ok(false);
        }
        let linked = self.concentration_id()?;
        if self.preview["option"]["concentration"] == true && linked.is_none() {
            return Ok(false);
        }
        Ok(linked.is_none()
            || concentration::current(tx, campaign, self.character_id).await? == linked)
    }
    fn described(&self) -> bool {
        self.selection.targets.is_empty()
            || self
                .selection
                .targets
                .iter()
                .any(|t| matches!(t, Target::Description { .. } | Target::Area { .. }))
    }
    pub(super) async fn creatures(
        &self,
        tx: &mut Tx<'_>,
        actor: &GameActor,
        campaign: Uuid,
        cast: Uuid,
    ) -> Result<Vec<Value>> {
        if !self.legal_target() {
            return Ok(Vec::new());
        }
        let origin = if actor.is_dm && self.form_reselection().is_some() {
            Some(self.ongoing_spell_origin(tx, campaign).await?)
        } else {
            None
        };
        let rows = combat::cast_creature_effect_targets(
            tx,
            campaign,
            actor,
            self.character_id,
            cast,
            origin,
        )
        .await?;
        Ok(rows.into_iter().filter(|row| self.described() || self.selection.targets.iter().any(|t|
            matches!(t,Target::Creature { id } if row["presentationId"] == id.to_string() || row["participantId"] == id.to_string())
        )).map(|mut row| {
            if actor.is_dm && row["participantId"].as_str().and_then(|id| Uuid::parse_str(id).ok())
                .is_some_and(|id| self.blocks_creature(id)) {
                row["antimagicProtected"] = json!(true);
            }
            row
        }).collect())
    }
    pub(super) async fn indexed_saving_throw(
        &self,
        tx: &mut Tx<'_>,
        campaign: Uuid,
        cast: Uuid,
        index: usize,
    ) -> Result<Option<super::reports::CastSave>> {
        self.saving_throw_context(tx, campaign, cast, index, false)
            .await
    }

    async fn saving_throw_context(
        &self,
        tx: &mut Tx<'_>,
        campaign: Uuid,
        cast: Uuid,
        index: usize,
        existing: bool,
    ) -> Result<Option<super::reports::CastSave>> {
        use grimoria_compendium::builder::Ability;
        if (self.status != "confirmed" && !(existing && self.status == "resolved"))
            || !self.legal_target()
        {
            return Ok(None);
        }
        let Some(ability) = self
            .spell_data
            .as_ref()
            .and_then(|data| data.0.pointer("/save/ability"))
            .and_then(|ability| serde_json::from_value::<Ability>(ability.clone()).ok())
        else {
            return Ok(None);
        };
        let Some(dc) = self
            .preview
            .pointer("/option/saveDc")
            .and_then(Value::as_i64)
            .and_then(|value| i32::try_from(value).ok())
            .filter(|dc| *dc > 0)
        else {
            return Ok(None);
        };
        let effect = &self.preview["metamagicEffect"];
        let affected = effect["targets"]
            .as_array()
            .is_some_and(|targets| targets.contains(&json!(index)));
        let mode = if affected {
            match effect["save"].as_str() {
                Some("automaticSuccess") => return Ok(None),
                Some("disadvantageFirst")
                    if !existing
                        && self
                            .result
                            .as_ref()
                            .and_then(|result| result["entries"].as_array())
                            .is_some_and(|rows| {
                                rows.iter().any(|entry| {
                                    entry["kind"] == "saveTotal"
                                        && (entry["targetIndex"].is_null()
                                            || entry["targetIndex"] == json!(index))
                                })
                            }) =>
                {
                    return Ok(None);
                }
                Some("disadvantage" | "disadvantageFirst") => "disadvantage",
                _ => "normal",
            }
        } else {
            "normal"
        };
        let Some(target) = self.selection.targets.get(index) else {
            return Ok(None);
        };
        let registration = self
            .recipients(tx, campaign, cast)
            .await?
            .into_iter()
            .find(|row| match target {
                Target::Caster => row.character_id == self.character_id,
                Target::Person { id } => row.token == *id,
                _ => false,
            });
        let Some(row) = registration.filter(|row| !row.antimagic_protected) else {
            return Ok(None);
        };
        Ok(Some(super::reports::CastSave {
            character: row.character_id,
            stat: format!("saving-throw.{}", ability.key()),
            dc,
            mode,
        }))
    }

    pub(super) async fn recipients(
        &self,
        tx: &mut Tx<'_>,
        campaign: Uuid,
        cast: Uuid,
    ) -> Result<Vec<RecipientRow>> {
        if !self.legal_target() {
            return Ok(Vec::new());
        }
        let mut rows: Vec<RecipientRow> = sqlx::query_as("SELECT c.id AS character_id,c.name,s.revision,
            COALESCE(hp.configuration->>'mode'='manual',false) AS manual_damage,
            grimoria.character_reveal_target(c.reveal_target_id,m.joined_at) AS token,
            f.effect_id IS NOT NULL AS applied,
            s.state#>'{magicSuppression,character}' AS magic_zones,
            CASE WHEN s.state#>>'{transformation,effectId}'=f.effect_id::text
              AND s.state#>'{transformation,suspended}' IS NULL
              THEN CASE WHEN s.state#>'{transformation,object}' IS NOT NULL
                         THEN jsonb_build_object('effectId',f.effect_id,'object',s.state#>'{transformation,object}')
                         ELSE jsonb_build_object('effectId',f.effect_id,'form',s.state#>'{transformation,form}') END
            END AS active_form
            FROM grimoria.characters c JOIN grimoria.character_sheets s ON s.character_id=c.id
            JOIN grimoria.memberships m ON (m.campaign_id,m.account_id)=(c.campaign_id,c.account_id)
            JOIN grimoria.accounts a ON a.id=c.account_id
            LEFT JOIN grimoria.magic_cast_effects f ON f.cast_id=$2 AND f.character_id=c.id
            LEFT JOIN grimoria.character_hp_rules hp ON (hp.campaign_id,hp.character_id)=(c.campaign_id,c.id)
            WHERE c.campaign_id=$1 AND c.status='active' AND m.revoked_at IS NULL AND NOT a.suspended
            ORDER BY c.name,c.id").bind(campaign).bind(cast).fetch_all(&mut **tx).await?;
        if self.form_reselection().is_some()
            && rows
                .iter()
                .any(|row| row.active_form.is_some() && row.magic_zones.is_some())
        {
            let origin = self.ongoing_spell_origin(tx, campaign).await?;
            for row in &mut rows {
                if row.magic_zones.as_ref().is_some_and(|zones| {
                    zones
                        .0
                        .values()
                        .any(|profile| profile.suppresses_ongoing_spell(origin))
                }) {
                    row.active_form = None;
                }
            }
        }
        Ok(rows
            .into_iter()
            .map(|mut row| {
                row.antimagic_protected = self.blocks_character(row.character_id);
                row
            })
            .filter(|row| {
                self.described()
                    || self.selection.targets.iter().any(|t| match t {
                        Target::Caster => row.character_id == self.character_id,
                        Target::Person { id } => row.token == *id,
                        _ => false,
                    })
            })
            .collect())
    }
}

async fn view(
    State(pool): State<PgPool>,
    Path((campaign, id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<Value>> {
    let (mut tx, actor) = context(&pool, &headers, campaign).await?;
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    let session = live_session(&mut tx, campaign)
        .await?
        .ok_or_else(Problem::missing)?;
    let cast = read(&mut tx, campaign, id, session).await?;
    let removes_item_curses = cast.removes_item_curses();
    let restores_reduction = cast.restores_reduction();
    let remedy_used = (removes_item_curses || restores_reduction)
        && sqlx::query_scalar(
            "SELECT EXISTS(SELECT FROM grimoria.magic_cast_effects WHERE cast_id=$1)",
        )
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    let available = !remedy_used && cast.available(&mut tx, campaign).await?;
    let mut targets = if available {
        cast.recipients(&mut tx, campaign, id).await?
    } else {
        Vec::new()
    };
    let restorable = if available && restores_reduction {
        restoration::options(&mut tx, campaign, &cast, &targets).await?
    } else {
        Default::default()
    };
    if restores_reduction && !removes_item_curses {
        targets.retain(|row| restorable.contains_key(&row.character_id));
    }
    let creatures = if available && !removes_item_curses && !restores_reduction {
        cast.creatures(&mut tx, &actor, campaign, id).await?
    } else {
        Vec::new()
    };
    let reselection = if available
        && let Some(rule) = reselection::rule_for_read(&mut tx, campaign, &cast).await?
    {
        let expected_turn =
            AbilityCombat::read(&mut tx, campaign, cast.character_id, &actor, false)
                .await?
                .as_ref()
                .map(AbilityCombat::turn);
        Some(json!({"rule":rule,"expectedTurn":expected_turn,"casterId":cast.character_id}))
    } else {
        None
    };
    let object_form = if available {
        object_form::options(&mut tx, campaign, &actor, id, &cast).await?
    } else {
        None
    };
    tx.commit().await?;
    let required_outcome = cast.expected_outcome();
    let creature_to_object = cast.to_object()?;
    let permits_willing = required_outcome == Some(Outcome::Willing)
        || cast
            .transformation
            .as_ref()
            .is_some_and(|rule| rule.0.permits_willing());
    let mut view = json!({"castRevision":cast.revision,"sessionId":session,"membershipEpoch":actor.membership_epoch,
        "targets":targets,"creatures":creatures,"requiresWholeTargetInside":cast.whole_target_inside,
        "requiresForm":cast.transformation.is_some(),
        "gearChoices":cast.transformation.as_ref().and_then(|rule|rule.0.gear_choices()),
        "formReselection":reselection,
        "requiresSeenForm":cast.transformation.as_ref().is_some_and(|rule|rule.0.requires_seen()),
        "offersTemporaryChoice":cast.transformation.as_ref().is_some_and(|rule| rule.0.offers_temporary_choice()),
        "permitsWilling":permits_willing,
        "requiresShapechangerAttestation":cast.transformation.as_ref().is_some_and(|rule| rule.0.requires_shapechanger_attestation()),
        "requiredOutcome":required_outcome,
        "requiresCurseTargetTouched":removes_item_curses,"available":available});
    if let Some(rule) = creature_to_object {
        view["creatureToObject"] = json!(rule);
        view["creatureToObject"]["rangeFeet"] = cast.preview["option"]["range"]["feet"].clone();
    }
    if let Some(target) = object_form {
        view["objectForm"] = target;
    }
    if restores_reduction {
        view["restoresReduction"] = json!(true);
        view["restorableReductions"] = json!(restorable);
    }
    Ok(Json(view))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FormQuery {
    character_id: Option<Uuid>,
    encounter_id: Option<Uuid>,
    participant_id: Option<Uuid>,
    #[serde(default)]
    q: String,
}

async fn forms(
    State(pool): State<PgPool>,
    Path((campaign, id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Query(input): Query<FormQuery>,
) -> Result<Json<Value>> {
    let (mut tx, actor) = context(&pool, &headers, campaign).await?;
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    let session = live_session(&mut tx, campaign)
        .await?
        .ok_or_else(Problem::missing)?;
    let cast = read(&mut tx, campaign, id, session).await?;
    let definition = cast.transformation.as_ref().ok_or_else(Problem::missing)?;
    if !cast.available(&mut tx, campaign).await? {
        return Err(Problem::missing());
    }
    use transformation::reselection::Targets;
    let reselection = reselection::rule_for_read(&mut tx, campaign, &cast).await?;
    let limit = match (input.character_id, input.encounter_id, input.participant_id) {
        (Some(character), None, None) => {
            let can_reselect = reselection.is_some_and(|rule| {
                matches!(rule.targets, Targets::Affected) || character == cast.character_id
            });
            if !cast
                .recipients(&mut tx, campaign, id)
                .await?
                .iter()
                .any(|recipient| {
                    recipient.character_id == character
                        && (!recipient.applied || can_reselect && recipient.active_form.is_some())
                        && !recipient.antimagic_protected
                })
            {
                return Err(Problem::missing());
            }
            sqlx::query_scalar(
                "SELECT (state->>'level')::double precision FROM grimoria.character_sheets
                 WHERE campaign_id=$1 AND character_id=$2",
            )
            .bind(campaign)
            .bind(character)
            .fetch_one(&mut *tx)
            .await?
        }
        (None, Some(encounter), Some(participant)) => {
            let can_reselect =
                reselection.is_some_and(|rule| matches!(rule.targets, Targets::Affected));
            if !cast
                .creatures(&mut tx, &actor, campaign, id)
                .await?
                .iter()
                .any(|row| {
                    row["encounterId"] == encounter.to_string()
                        && row["participantId"] == participant.to_string()
                        && (row["applied"] == false
                            || can_reselect && row["activeForm"].is_object())
                        && row["antimagicProtected"] != true
                })
            {
                return Err(Problem::missing());
            }
            if let Some(maximum) = definition.0.fixed_challenge_limit() {
                maximum
            } else {
                combat::transformation_challenge(&mut tx, campaign, session, encounter, participant)
                    .await?
            }
        }
        _ => return Err(Problem::bad("Seleziona un destinatario.")),
    };
    if input.q.chars().count() > 80 {
        return Err(Problem::bad(
            "La ricerca può contenere al massimo 80 caratteri.",
        ));
    }
    let forms = definition
        .0
        .forms(&mut tx, campaign, limit, input.q.trim(), &[])
        .await?;
    tx.commit().await?;
    Ok(Json(json!({"forms":forms})))
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Apply {
    protocol_version: u32,
    command_id: Uuid,
    expected_membership_epoch: Uuid,
    expected_session_id: Uuid,
    expected_revision: i32,
    cast_revision: i32,
    character_id: Option<Uuid>,
    encounter_id: Option<Uuid>,
    participant_id: Option<Uuid>,
    attested_outcome: Option<Outcome>,
    #[serde(skip_serializing_if = "Option::is_none")]
    transformation: Option<transformation::Selection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    creature_to_object: Option<transformation::object::Selection>,
    #[serde(default)]
    whole_target_inside: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    curse_target_touched: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    restoration: Option<restoration::Selection>,
}

async fn apply(
    State(pool): State<PgPool>,
    Path((campaign, id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<Apply>,
) -> Result<Json<Value>> {
    let (mut tx, actor) = context(&pool, &headers, campaign).await?;
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    require_enrollment(&actor, input.expected_membership_epoch)?;
    let session = input.expected_session_id;
    require_session(&mut tx, campaign, Some(session)).await?;
    concentration::lock(&mut tx, campaign).await?;
    if input
        .transformation
        .as_ref()
        .is_some_and(transformation::Selection::selects_gear)
    {
        inventory::lock_campaign(&mut tx, campaign, true).await?;
    }
    let meta = CommandMeta {
        protocol_version: input.protocol_version,
        command_id: input.command_id,
    };
    if let Some(receipt) = reserve(
        &mut tx,
        campaign,
        &actor,
        &meta,
        "magic.effect_applied",
        &(id, &input),
    )
    .await?
    {
        tx.commit().await?;
        return Ok(Json(receipt));
    }
    let cast = read(&mut tx, campaign, id, session).await?;
    let combat = AbilityCombat::read(&mut tx, campaign, cast.character_id, &actor, true).await?;
    let revision: i32 =
        sqlx::query_scalar("SELECT revision FROM grimoria.magic_casts WHERE id=$1 FOR UPDATE")
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
    if revision != input.cast_revision
        || revision != cast.revision
        || !cast.available(&mut tx, campaign).await?
    {
        return Err(stale());
    }
    let object_rule = if let Some(choice) = &input.creature_to_object {
        let rule = cast.to_object()?.ok_or_else(stale)?;
        let range = cast
            .preview
            .pointer("/option/range/feet")
            .and_then(Value::as_f64)
            .ok_or_else(stale)?;
        if input.transformation.is_some()
            || f64::from(choice.distance_feet) > range
            || cast.concentration_id()?.is_none()
            || !matches!(
                input.attested_outcome,
                Some(Outcome::Willing | Outcome::FailedSave)
            )
        {
            return Err(Problem::conflict(
                "Attesta un solo profilo, il bersaglio entro portata e il consenso o un tiro salvezza fallito.",
            ));
        }
        let mut blocked_by_roll = false;
        if let Some(saving_throw) = cast
            .saving_throw_context(&mut tx, campaign, id, 0, true)
            .await?
        {
            blocked_by_roll = super::reports::recorded_save_blocks_failed_attestation(
                &mut tx,
                campaign,
                id,
                session,
                &saving_throw,
            )
            .await?;
        }
        if cast.selection.targets.len() > 1 || cast.object_save_succeeded() || blocked_by_roll {
            return Err(Problem::conflict(
                "La forma oggetto richiede un solo bersaglio e un esito compatibile con il lancio registrato.",
            ));
        }
        Some(rule)
    } else {
        let expected_outcome = cast.expected_outcome();
        let attended_willing = input.attested_outcome == Some(Outcome::Willing)
            && cast
                .transformation
                .as_ref()
                .is_some_and(|rule| rule.0.permits_willing());
        if input.attested_outcome != expected_outcome && !attended_willing {
            return Err(Problem::conflict(
                "Conferma l’esito previsto dalla fonte per questo destinatario.",
            ));
        }
        if input.transformation.is_some() != cast.transformation.is_some() {
            return Err(Problem::bad(
                "Seleziona un profilo soltanto per una fonte di trasformazione.",
            ));
        }
        None
    };
    if input.whole_target_inside && !cast.whole_target_inside {
        return Err(Problem::bad(
            "Questa fonte non prevede una verifica di inclusione nell’area.",
        ));
    }
    let removes_item_curses = cast.removes_item_curses();
    let restores_reduction = cast.restores_reduction();
    if input.restoration.is_some()
        && (!restores_reduction
            || input.curse_target_touched
            || input.whole_target_inside
            || input.character_id.is_none()
            || input.encounter_id.is_some()
            || input.participant_id.is_some())
    {
        return Err(Problem::bad(
            "Seleziona un solo rimedio e il personaggio toccato.",
        ));
    }
    if restores_reduction && !removes_item_curses && input.restoration.is_none() {
        return Err(Problem::bad("Seleziona una riduzione da ripristinare."));
    }
    if removes_item_curses
        && input.restoration.is_none()
        && (!input.curse_target_touched
            || input.character_id.is_none()
            || input.encounter_id.is_some()
            || input.participant_id.is_some())
    {
        return Err(Problem::bad(
            "Attesta il contatto con il personaggio da liberare dalla maledizione.",
        ));
    }
    if !removes_item_curses && input.curse_target_touched {
        return Err(Problem::bad("La fonte non rimuove maledizioni."));
    }
    let applied: i64 = sqlx::query_scalar("SELECT (SELECT count(*) FROM grimoria.magic_cast_effects WHERE cast_id=$1) + (SELECT count(*) FROM grimoria.magic_cast_creature_effects WHERE cast_id=$1)")
        .bind(id).fetch_one(&mut *tx).await?;
    let max = cast
        .preview
        .pointer("/option/targetLimit/maximum")
        .and_then(Value::as_u64);
    let declarations = &cast.selection.targets;
    let attests_group = cast.transformation.as_ref().is_some_and(|rule| {
        rule.0.reselection().is_some_and(|rule| {
            matches!(rule.targets, transformation::reselection::Targets::Affected)
        })
    });
    let bounded_list = !declarations.is_empty()
        && !declarations.iter().any(|t| {
            matches!(t, Target::Area { .. })
                || attests_group && matches!(t, Target::Description { .. })
        });
    if (removes_item_curses || restores_reduction || cast.to_object()?.is_some()) && applied >= 1
        || max.is_some_and(|n| applied as u64 >= n)
        || bounded_list && applied as usize >= declarations.len()
    {
        return Err(Problem::conflict(
            "Tutti i destinatari consentiti hanno già ricevuto l’effetto.",
        ));
    }
    let concentration = cast.concentration_id()?;
    // The concentration clock already advances all of its dependants. Other
    // timed effects start at the actual cast boundary, even after a retry.
    let rounds = if cast.effect_boundary.is_some() {
        Some(1)
    } else if let Some(rounds) = &cast.effect_rounds {
        Some(rounds.0)
    } else {
        concentration::rounds(&cast.preview["option"]["duration"])
    };
    let duration = if concentration.is_some() {
        None
    } else if let Some(rounds) = rounds {
        let boundary = cast.completion_boundary();
        if boundary != combat.as_ref().and_then(AbilityCombat::casting_boundary) {
            return Err(Problem::conflict(
                "Il turno del lancio è terminato. Verifica la durata residua nel pannello Effetti.",
            ));
        }
        Some(if let Some(boundary) = &cast.effect_boundary {
            let anchor = boundary.anchor();
            combat.as_ref().map_or_else(
                || Duration::unanchored_at(cast.character_id, anchor, 1),
                |c| c.until_next_boundary(cast.character_id, anchor),
            )
        } else {
            combat.as_ref().map_or_else(
                || Duration::unanchored(cast.character_id, rounds),
                |c| c.duration(cast.character_id, rounds),
            )
        })
    } else {
        None
    };
    let release = cast.spell_release_id.ok_or_else(stale)?;
    let budget = recipients::Budget::read(&mut tx, id, &cast).await?;
    let willing_attested = input.attested_outcome == Some(Outcome::Willing);
    let object_form =
        object_rule
            .zip(input.creature_to_object.as_ref())
            .map(|(definition, selection)| transformation::object::Form {
                definition,
                selection,
                source: &cast.selection.spell,
                release,
            });
    let mut receipt = match (input.character_id, input.encounter_id, input.participant_id) {
        (Some(character), None, None) => {
            if cast.blocks_character(character) {
                return Err(Problem::conflict(
                    "Il destinatario era protetto dall’antimagia al rilascio del lancio.",
                ));
            }
            recipients::Budget::require(budget.as_ref(), "character", character)?;
            let (sheet, _) = lock_sheets(&mut tx, campaign, character, &actor, None, true).await?;
            if sheet.revision != input.expected_revision
                || !cast
                    .recipients(&mut tx, campaign, id)
                    .await?
                    .iter()
                    .any(|row| row.character_id == character && !row.applied)
            {
                return Err(stale());
            }
            if transformation::object::is_effective(&sheet.state) {
                return Err(stale());
            }
            let target_size = if object_form.is_some() {
                if !sheet.playable(&mut tx).await?.alive {
                    return Err(Problem::conflict("Il bersaglio deve essere vivo."));
                }
                crate::platform::builder::storage::combat_runtime(
                    &mut tx, campaign, &actor, character, false,
                )
                .await?
                .and_then(|runtime| runtime.statistics.values.get("size").map(|stat| stat.value))
            } else {
                None
            };
            let consequence = effects::CastEffect {
                campaign,
                character,
                source: &cast.selection.spell,
                release,
                session,
                command: meta.command_id,
                duration,
                concentration,
                whole_target_inside: input.whole_target_inside,
            };
            let ground = if let Some((definition, selection)) = cast
                .transformation
                .as_ref()
                .zip(input.transformation.as_ref())
            {
                inventory::shape::apply(
                    &mut tx,
                    &actor,
                    inventory::shape::Change {
                        campaign,
                        character,
                        session,
                        command: meta,
                        definition: &definition.0,
                        selection,
                    },
                )
                .await?
            } else {
                None
            };
            let revision = if let Some(selected) = input.restoration.as_ref() {
                restoration::apply(&mut tx, &actor, &consequence, &sheet, selected).await?
            } else {
                let revision = save(&mut tx, campaign, character, None, None).await?;
                let origin = cast.spell_origin();
                effects::apply_cast_effect_with_form(
                    &mut tx,
                    &actor,
                    consequence,
                    cast.transformation
                        .map(|rule| rule.0)
                        .zip(input.transformation.as_ref()),
                    object_form.as_ref().map(|form| (form, target_size)),
                    origin,
                    willing_attested,
                    input.attested_outcome.is_some(),
                )
                .await?;
                revision
            };
            sqlx::query("INSERT INTO grimoria.magic_cast_effects(cast_id,character_id,effect_id) VALUES($1,$2,$3)")
                .bind(id).bind(character).bind(meta.command_id).execute(&mut *tx).await?;
            let mut receipt = json!({"effectId":meta.command_id,"revision":revision});
            if let Some(ground) = ground {
                receipt["depositId"] = json!(ground);
            }
            receipt
        }
        (None, Some(encounter), Some(participant)) => {
            if cast.blocks_creature(participant) {
                return Err(Problem::conflict(
                    "Il destinatario era protetto dall’antimagia al rilascio del lancio.",
                ));
            }
            recipients::Budget::require(budget.as_ref(), "creature", participant)?;
            let recipients = cast.creatures(&mut tx, &actor, campaign, id).await?;
            if !recipients.iter().any(|r| {
                r["encounterId"] == encounter.to_string()
                    && r["participantId"] == participant.to_string()
                    && r["applied"] == false
            }) {
                return Err(stale());
            }
            let origin = cast.spell_origin();
            combat::apply_cast_creature_effect(
                &mut tx,
                &actor,
                combat::CastCreatureEffect {
                    campaign,
                    encounter,
                    participant,
                    session,
                    expected_revision: input.expected_revision,
                    cast_id: id,
                    command: meta.command_id,
                    source: &cast.selection.spell,
                    release,
                    duration,
                    concentration,
                    whole_target_inside: input.whole_target_inside,
                    willing_attested,
                    cast_outcome_attested: input.attested_outcome.is_some(),
                    origin,
                },
                cast.transformation
                    .map(|rule| rule.0)
                    .zip(input.transformation.as_ref()),
                object_form,
            )
            .await?
        }
        _ => {
            return Err(Problem::bad(
                "Seleziona un personaggio oppure un partecipante all’incontro.",
            ));
        }
    };
    receipt["intentId"] = json!(id);
    complete(&mut tx, campaign, &actor, &meta, &receipt).await?;
    tx.commit().await?;
    Ok(Json(receipt))
}
