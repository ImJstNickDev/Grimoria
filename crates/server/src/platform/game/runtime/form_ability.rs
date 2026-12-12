use super::*;
use crate::platform::{
    builder::storage::pin_reference,
    combat::{AbilityCombat, AbilityTurn},
    game::{
        effects::{self, timing::Duration},
        transformation::{
            self, Definition, Selection, Start,
            feature::{self, CostAction, Learning},
        },
    },
};
use axum::routing::post;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Activate {
    pub reference: EntryRef,
    pub selection: Selection,
    pub expected_turn: Option<AbilityTurn>,
    #[serde(default)]
    pub confirmed_at_table: bool,
    #[serde(default)]
    pub seen: bool,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Knowledge {
    forms: BTreeSet<EntryRef>,
    replacement_rest: Option<Uuid>,
}

fn knowledge(sheet: &LockedSheet, source: &EntryRef) -> Result<Knowledge> {
    sheet.state["formKnowledge"]
        .get(source.key())
        .map(|saved| serde_json::from_value(saved.clone()).map_err(|_| Problem::internal()))
        .transpose()
        .map(Option::unwrap_or_default)
}

pub(super) fn routes() -> Router<PgPool> {
    Router::new().route(
        "/api/v1/campaigns/{campaign}/characters/{character}/runtime/forms",
        post(candidates),
    )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Search {
    reference: EntryRef,
    #[serde(default)]
    q: String,
}

async fn candidates(
    State(pool): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<Search>,
) -> Result<Json<Value>> {
    let (mut tx, actor) = begin_mechanics(&pool, &headers, campaign).await?;
    require_module_tx(&mut tx, campaign, "character-builder").await?;
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    if input.q.chars().count() > 80 {
        return Err(Problem::bad(
            "La ricerca può contenere al massimo 80 caratteri.",
        ));
    }
    let (sheet, _) = lock_sheets(&mut tx, campaign, character, &actor, None, false).await?;
    let references =
        sheet_references(&mut tx, campaign, actor.account_id, actor.is_dm, character).await?;
    let rule = rule(&mut tx, &sheet, &references, &input.reference).await?;
    let limits = rule
        .definition
        .activation()?
        .at_level(rule.class_level)
        .ok_or_else(Problem::internal)?;
    let prohibited: Vec<_> = limits.prohibits().iter().cloned().collect();
    let forms = rule
        .definition
        .forms(
            &mut tx,
            campaign,
            limits.maximum_challenge(),
            input.q.trim(),
            &prohibited,
        )
        .await?;
    tx.commit().await?;
    Ok(Json(json!({"forms":forms})))
}

pub(super) struct Rule<'a> {
    pin: &'a SheetReference,
    definition: Definition,
    class_level: u8,
}

async fn acquired<'a>(
    tx: &mut Tx<'_>,
    sheet: &LockedSheet,
    references: &'a [SheetReference],
) -> Result<Vec<Rule<'a>>> {
    let acquired: Vec<_> = references
        .iter()
        .filter(|pin| pin.kind == "feature" || pin.kind == "trait")
        .filter_map(|pin| resources::acquired(pin, &sheet.report))
        .collect();
    let rows: Vec<(Uuid, String, DbJson<Definition>)> = sqlx::query_as(
        "SELECT e.release_id,e.entry_id,e.entry#>'{data,transformation}'
         FROM (SELECT DISTINCT * FROM unnest($1::uuid[], $2::text[]) a(release_id,entry_id)) p
         JOIN grimoria.catalog_entry_details e USING(release_id,entry_id)
         WHERE e.entry#>'{data,transformation,activation}' IS NOT NULL",
    )
    .bind(
        acquired
            .iter()
            .map(|pin| pin.release_id)
            .collect::<Vec<_>>(),
    )
    .bind(
        acquired
            .iter()
            .map(|pin| pin.entry_id.as_str())
            .collect::<Vec<_>>(),
    )
    .fetch_all(&mut **tx)
    .await?;
    let mut rules = Vec::new();
    for (release, id, DbJson(definition)) in rows {
        let config = definition.activation()?;
        let pin = acquired
            .iter()
            .copied()
            .find(|pin| pin.release_id == release && pin.entry_id == id)
            .ok_or_else(Problem::internal)?;
        let class_level = resources::rows(&sheet.build["classes"])
            .filter_map(resources::read_reference)
            .filter(|entry| {
                entry.entry_id == config.class()
                    && references.iter().any(|pin| same_reference(pin, entry))
            })
            .count()
            .try_into()
            .map_err(|_| Problem::internal())?;
        if config.at_level(class_level).is_some() {
            rules.push(Rule {
                pin,
                definition,
                class_level,
            });
        }
    }
    Ok(rules)
}

async fn rule<'a>(
    tx: &mut Tx<'_>,
    sheet: &LockedSheet,
    references: &'a [SheetReference],
    source: &EntryRef,
) -> Result<Rule<'a>> {
    acquired(tx, sheet, references)
        .await?
        .into_iter()
        .find(|rule| same_reference(rule.pin, source))
        .ok_or_else(Problem::missing)
}

fn current_effect(state: &Value, source: &EntryRef) -> Result<Option<Uuid>> {
    let Some(active) = transformation::Active::read(state.get("transformation"))? else {
        return Ok(None);
    };
    Ok(resources::rows(&state["effects"]).find_map(|effect| {
        let id = Uuid::parse_str(effect["id"].as_str()?).ok()?;
        (active.belongs_to(id)
            && resources::read_reference(&effect["reference"]).as_ref() == Some(source))
        .then_some(id)
    }))
}

pub(super) async fn view(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &LockedSheet,
    references: &[SheetReference],
) -> Result<Vec<Value>> {
    let rules = acquired(tx, sheet, references).await?;
    if rules.is_empty() {
        return Ok(Vec::new());
    }
    let turn = AbilityCombat::read(tx, campaign, sheet.character_id, actor, false)
        .await?
        .as_ref()
        .map(AbilityCombat::turn);
    let mut rows = Vec::with_capacity(rules.len());
    for rule in rules {
        let reference = resources::entry_reference(rule.pin);
        let activation = rule.definition.activation()?;
        let limits = activation
            .at_level(rule.class_level)
            .ok_or_else(Problem::internal)?;
        let known = knowledge(sheet, &reference)?;
        let forms: Vec<_> = known
            .forms
            .into_iter()
            .filter_map(|form| {
                let pin = references.iter().find(|pin| same_reference(pin, &form))?;
                Some(json!({"form":form,"name":pin.name}))
            })
            .collect();
        rows.push(
            json!({"reference":reference,"name":rule.pin.name,"classLevel":rule.class_level,
            "learning":activation.learning(),"knownForms":limits.known_forms(),"forms":forms,
            "maximumChallenge":limits.maximum_challenge(),"expectedTurn":turn,
            "offersTemporaryChoice":rule.definition.offers_temporary_choice(),
            "activeEffectId":current_effect(&sheet.state,&reference)?}),
        );
    }
    Ok(rows)
}

pub(super) async fn learn(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &mut LockedSheet,
    references: &[SheetReference],
    reference: &EntryRef,
    forms: &BTreeSet<EntryRef>,
) -> Result<Mutation> {
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    let rule = rule(tx, sheet, references, reference).await?;
    let feature = rule.definition.activation()?;
    let limits = feature
        .at_level(rule.class_level)
        .ok_or_else(Problem::internal)?;
    if feature.learning() != Learning::Known || Some(forms.len()) != limits.known_forms() {
        return Err(Problem::bad(
            "Scegli il numero di forme previsto dal livello della capacità.",
        ));
    }
    let mut before = knowledge(sheet, reference)?;
    let removed = before.forms.difference(forms).count();
    if removed > 0 {
        let recent: Option<Uuid> = sqlx::query_scalar(
            "SELECT r.id FROM grimoria.character_rests r JOIN grimoria.character_rest_progress p
               ON (r.campaign_id,r.id)=(p.campaign_id,p.rest_id)
             JOIN grimoria.memberships m ON m.campaign_id=r.campaign_id
             WHERE r.campaign_id=$1 AND p.character_id=$2 AND m.account_id=$3
               AND m.revoked_at IS NULL AND m.joined_at=p.owner_joined_at
               AND r.kind='long' AND r.requirements_confirmed
             ORDER BY r.declared_at DESC,r.id DESC LIMIT 1",
        )
        .bind(campaign)
        .bind(sheet.character_id)
        .bind(sheet.account_id)
        .fetch_optional(&mut **tx)
        .await?;
        if removed != 1 || recent.is_none() || recent == before.replacement_rest {
            return Err(Problem::conflict(
                "Puoi sostituire una forma dopo ogni riposo lungo.",
            ));
        }
        before.replacement_rest = recent;
    }
    for form in forms {
        rule.definition
            .validate_feat_form(tx, campaign, form, limits)
            .await?;
        let release: Uuid = sqlx::query_scalar(
            "SELECT release_id FROM grimoria.campaign_catalog_entries
             WHERE campaign_id=$1 AND pack_id=$2 AND version=$3 AND entry_id=$4 AND revision=$5",
        )
        .bind(campaign)
        .bind(&form.pack_id)
        .bind(&form.pack_version)
        .bind(&form.entry_id)
        .bind(form.revision)
        .fetch_one(&mut **tx)
        .await?;
        pin_reference(
            tx,
            campaign,
            sheet.account_id,
            sheet.character_id,
            release,
            form,
        )
        .await?;
    }
    let previous = before.forms.len();
    before.forms.clone_from(forms);
    if sheet.state.get("formKnowledge").is_none() {
        sheet.state["formKnowledge"] = json!({});
    }
    sheet.state["formKnowledge"][reference.key()] = json!(before);
    Ok(Mutation::Resources {
        before: json!({"knownForms":previous}),
        after: json!({"knownForms":forms.len()}),
        update_private: false,
    })
}

async fn pay_action(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    combat: &mut Option<AbilityCombat>,
    expected_turn: Option<AbilityTurn>,
    action: CostAction,
    table_confirmed: bool,
) -> Result<()> {
    if combat.as_ref().map(AbilityCombat::turn) != expected_turn {
        return Err(Problem::conflict(
            "Il turno è cambiato. Aggiorna la scheda.",
        ));
    }
    if let Some(window) = combat {
        match action {
            CostAction::Action => {
                window
                    .spell_payment(tx, campaign, actor, "action", None, true)
                    .await?
            }
            CostAction::BonusAction => window.spend_bonus(tx, campaign, actor).await?,
        };
    } else if !table_confirmed {
        return Err(Problem::bad("Conferma l’impiego dell’azione al tavolo."));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn activate(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &mut LockedSheet,
    access: &CharacterAccess,
    references: &[SheetReference],
    command: Uuid,
    input: &Activate,
    mut combat: Option<AbilityCombat>,
) -> Result<Mutation> {
    let source = &input.reference;
    let rule = rule(tx, sheet, references, source).await?;
    let activation = rule.definition.activation()?;
    let limits = activation
        .at_level(rule.class_level)
        .ok_or_else(Problem::internal)?;
    let form = feature::selected_reference(&input.selection);
    if !feature::worn(&input.selection).is_empty() {
        if !actor.is_dm {
            return Err(Problem::forbidden());
        }
        let inventory = equipment::sheet_items(tx, campaign, sheet.character_id).await?;
        if feature::worn(&input.selection).iter().any(|id| {
            !inventory
                .owned()
                .iter()
                .any(|item| item.id == *id && item.runtime["equipped"] == true)
        }) {
            return Err(Problem::conflict(
                "L’equipaggiamento selezionato non è indossato dal personaggio.",
            ));
        }
    }
    if effects::activation_incapacitated(&sheet.state)? || sheet.state["hitPoints"]["current"] == 0
    {
        return Err(Problem::conflict(
            "Lo stato attuale del personaggio impedisce la trasformazione.",
        ));
    }
    match activation.learning() {
        Learning::Seen if !actor.is_dm || !input.seen => {
            return Err(Problem::conflict(
                "Il Dungeon Master deve confermare la forma osservata.",
            ));
        }
        Learning::Known if !knowledge(sheet, source)?.forms.contains(form) => {
            return Err(Problem::conflict(
                "Questa forma non è tra quelle conosciute.",
            ));
        }
        _ => {}
    }
    let available = policy::effective(tx, campaign, actor, access).await?;
    let mut after = json!({"effectId":command});
    let mut before = json!({});
    if !activation.unlimited(rule.class_level) {
        if !available.runtime[&RuntimeAction::SpendResource] {
            return Err(Problem::forbidden());
        }
        let resource = references
            .iter()
            .find(|pin| pin.entry_id == activation.resource() && pin.kind == "resource")
            .ok_or_else(Problem::missing)?;
        let pools = resources::visible_pools(&sheet.state, &sheet.report, references);
        let pool = pools
            .iter()
            .find(|pool| pool.derives_from(resource))
            .ok_or_else(|| Problem::conflict("La risorsa richiesta non è disponibile."))?;
        if rest::pending_resource_choice(tx, campaign, sheet, Some(pool.id)).await? {
            return Err(Problem::conflict("Completa prima la scelta del riposo."));
        }
        let (previous, next) =
            resources::update_balance(&pools, &mut sheet.state, pool.id, BalanceChange::Spend(1))?;
        before["resource"] = previous;
        after["resource"] = next;
    }
    pay_action(
        tx,
        campaign,
        actor,
        &mut combat,
        input.expected_turn,
        activation.action(),
        input.confirmed_at_table,
    )
    .await?;
    if let Some(effect) = current_effect(&sheet.state, source)? {
        feature::leave(&mut sheet.state, effect)?;
        before["effectId"] = json!(effect);
    }
    let rounds = u32::from(rule.class_level / 2) * 600;
    let duration = combat.as_ref().map_or_else(
        || Duration::unanchored(sheet.character_id, rounds),
        |window| window.duration(sheet.character_id, rounds),
    );
    effects::attach_feature_transformation(
        tx,
        &mut sheet.state,
        effects::CatalogEffect {
            source,
            release: rule.pin.release_id,
            instance: command,
            concentration: None,
            duration: Some(duration),
            whole_target_inside: false,
            willing_attested: false,
        },
    )
    .await?;
    feature::start(
        tx,
        &mut sheet.state,
        Start {
            campaign,
            character: sheet.character_id,
            owner: sheet.account_id,
            effect: command,
            definition: rule.definition.clone(),
            selected: &input.selection,
        },
        rule.class_level,
        limits,
    )
    .await?;
    after["durationRounds"] = json!(rounds);
    Ok(Mutation::Resources {
        before,
        after,
        update_private: false,
    })
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn leave(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &mut LockedSheet,
    reference: &EntryRef,
    expected_turn: Option<AbilityTurn>,
    confirmed_at_table: bool,
    mut combat: Option<AbilityCombat>,
) -> Result<Mutation> {
    let effect = current_effect(&sheet.state, reference)?.ok_or_else(Problem::missing)?;
    pay_action(
        tx,
        campaign,
        actor,
        &mut combat,
        expected_turn,
        CostAction::BonusAction,
        confirmed_at_table,
    )
    .await?;
    feature::leave(&mut sheet.state, effect)?;
    Ok(Mutation::Resources {
        before: json!({"effectId":effect}),
        after: json!({"ended":true}),
        update_private: false,
    })
}
