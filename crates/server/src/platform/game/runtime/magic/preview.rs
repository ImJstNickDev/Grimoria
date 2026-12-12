use super::*;
use grimoria_compendium::magic::{Alteration, Edition, TurnCast};

pub(super) struct Preview {
    pub view: Value,
    pub option: OptionView,
    pub core_edition: Edition,
    pub release: Uuid,
    pub extra_cost: Vec<(Uuid, u32)>,
    pub target_check: Option<target_usage::Check>,
    pub save_advantage: bool,
    pub material_costs: BTreeMap<Uuid, i64>,
    pub turn: Option<(Uuid, i32, TurnCast)>,
    pub concentration: Option<Uuid>,
    pub ready: bool,
    pub fails_with_created_material: bool,
}

pub(super) async fn evaluate(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &LockedSheet,
    mut combat: Option<&mut AbilityCombat>,
    selection: &Selection,
) -> Result<Preview> {
    let opts = sources::options(
        tx,
        campaign,
        actor,
        sheet,
        &selection.spell,
        combat.as_deref(),
    )
    .await?;
    let mut option = opts
        .rows
        .into_iter()
        .find(|r| r.matches(selection))
        .ok_or_else(|| Problem::conflict("La fonte non concede questa modalità di lancio."))?;
    let mut missing = Vec::new();
    let summon_variant = match (&opts.summon_variants, selection.summon_variant.as_deref()) {
        (Some(variants), Some(id)) => Some(
            variants
                .iter()
                .find(|row| row["id"] == id)
                .ok_or_else(|| Problem::bad("La variante dell’evocazione non è disponibile."))?,
        ),
        (Some(variants), None) => {
            missing.push(if variants.is_empty() {
                "Nessuna variante dell’evocazione è disponibile."
            } else {
                "Scegli la variante dell’evocazione."
            });
            None
        }
        (None, Some(_)) => {
            return Err(Problem::bad(
                "Questa fonte non prevede una variante dell’evocazione.",
            ));
        }
        (None, None) => None,
    };

    if let Some(id) = selection.reaction_id {
        if option.turn_pool() != Some("reaction") {
            return Err(Problem::conflict(
                "L’opportunità richiede una modalità di lancio di reazione.",
            ));
        }
        reactions::check(tx, campaign, sheet, id, &selection.spell, combat.as_deref()).await?;
    }
    if opts.data.get("magicSuppression").is_some()
        && (!option.concentration || option.duration["kind"] != "timed")
    {
        return Err(Problem::conflict(
            "La fonte di soppressione richiede una concentrazione con durata.",
        ));
    }
    if option.mode == Mode::DmException {
        if !actor.is_dm {
            return Err(Problem::forbidden());
        }
        if selection.exception_reason.as_deref().is_none_or(|s| {
            s.trim().is_empty() || s.chars().count() > 300 || s.chars().any(char::is_control)
        }) {
            missing.push("Indica la motivazione dell’uso concesso dal Dungeon Master.");
        }
    } else if selection.exception_reason.is_some() {
        return Err(Problem::bad(
            "La motivazione riguarda solo un uso concesso dal Dungeon Master.",
        ));
    }
    if option.requires_no_casting_ability_attestation && !selection.attestations.no_casting_ability
    {
        missing
            .push("Conferma che la scheda trascritta non possiede una caratteristica di lancio.");
    }
    if !option.available {
        missing.push("Risorsa insufficiente.");
    }
    if crate::platform::game::effects::suppression::blocks_casting(&sheet.state)? {
        missing.push(checks::CAST_BLOCKED);
    }
    use crate::platform::game::transformation::CastingForm;
    if crate::platform::game::effects::activation_incapacitated(&sheet.state)?
        || matches!(opts.form, CastingForm::Prohibited)
        || sheet
            .state
            .pointer("/hitPoints/current")
            .and_then(Value::as_u64)
            == Some(0)
    {
        missing.push("Lo stato attuale del personaggio impedisce il lancio.");
    }
    if option.armor_training == Some(false) {
        missing.push("L’equipaggiamento attuale impedisce il lancio con questa fonte.");
    } else if option.armor_training.is_none() && !selection.attestations.armor_training {
        missing.push("Attesta l’addestramento richiesto dall’equipaggiamento indossato.");
    }
    if option.components["material"]["optionalConsumption"] == true {
        // Component exceptions (including Subtle Spell) apply to this casting.
        option.components["material"]["consumed"] = json!(selection.consume_optional_material);
    }
    let mut extra_cost = Vec::new();
    let mut save_advantage = false;
    let mut quickened_revised = false;
    let mut meta = match selection.metamagic.as_slice() {
        [] => None,
        [reference] => Some(
            opts.metamagic
                .iter()
                .find(|m| &m.reference == reference)
                .cloned()
                .ok_or_else(Problem::missing)?,
        ),
        _ => {
            return Err(Problem::bad(
                "Le opzioni selezionate non possono essere combinate al lancio.",
            ));
        }
    };
    let post_roll:Vec<_>=opts.metamagic.iter().filter(|m|m.kind.after_roll() && option.meta_profile.permits(m.kind,m.edition))
        .map(|m|json!({"reference":m.reference,"name":m.name,"kind":m.kind,"points":m.points,"charismaLimit":option.meta_profile.charisma_limit})).collect();
    let mut alteration = Value::Null;
    if let Some(meta) = &mut meta {
        alteration = metamagic::configure(
            meta,
            &mut option,
            selection,
            &opts.data,
            opts.character_level,
            &mut missing,
        )?;
        match metamagic::allocate(meta, &payment::totals(option.costs())?) {
            Ok(payments) => extra_cost = payments,
            Err(_) => missing.push("Punti insufficienti per la metamagia."),
        }
        quickened_revised = meta.kind == Alteration::Quickened && meta.edition == Edition::Revised;
        save_advantage = meta.kind == Alteration::Extended
            && meta.edition == Edition::Revised
            && option.concentration;
    } else if selection.meta_choices != MetaChoices::default() {
        return Err(Problem::bad("Seleziona prima la metamagia pertinente."));
    }
    if opts.data.get("castFormula").is_some() && option.formula.is_none() {
        missing.push("La formula del lancio richiede il livello o il modificatore della fonte.");
    }
    if opts.data.get("castDamageProfile").is_some() && option.damage_profile.is_empty() {
        missing.push("Il profilo dei danni richiede una cerchia valida per la fonte.");
    }
    match (
        option.damage_upcast.as_ref(),
        selection.damage_scaling_component,
    ) {
        (Some(rule), Some(index)) if rule.components.contains(&index) => {
            let component = option
                .damage_profile
                .get_mut(index)
                .ok_or_else(Problem::internal)?;
            component.count = component
                .count
                .checked_add(rule.additional_dice)
                .ok_or_else(Problem::internal)?;
        }
        (Some(_), None) => missing.push("Scegli quale componente riceve i dadi aggiuntivi."),
        (_, Some(_)) => {
            return Err(Problem::bad(
                "Questo lancio non permette di potenziare la componente scelta.",
            ));
        }
        (None, None) => {}
    }
    let identification = super::identification::enabled(&opts.data);
    if identification
        && !matches!(
            selection.targets.as_slice(),
            [Target::Caster
                | Target::Person { .. }
                | Target::Creature { .. }
                | Target::Object { .. }]
        )
    {
        return Err(Problem::bad(
            "Scegli un solo oggetto o una sola creatura da toccare.",
        ));
    }
    let mut targets = Vec::new();
    if selection.targets.len() > 64 {
        return Err(Problem::bad("Troppi bersagli in questa dichiarazione."));
    }
    if option.target_scope == Some("self") && selection.targets.as_slice() != [Target::Caster] {
        return Err(Problem::bad(
            "Questa fonte consente il lancio solo su sé stessi.",
        ));
    }
    let limit = option.target_limit.as_ref();
    if let Some(max) = limit.and_then(|l| l["maximum"].as_u64())
        && selection.targets.len() as u64 > max
    {
        return Err(Problem::bad(
            "Il numero di bersagli supera il limite del lancio.",
        ));
    }
    if !selection.allocations.is_empty() {
        let total = selection
            .allocations
            .iter()
            .map(|n| u64::from(*n))
            .sum::<u64>();
        if selection.allocations.len() != selection.targets.len()
            || selection.allocations.contains(&0)
            || !limit
                .is_some_and(|l| l["kind"] == "projectiles" && l["maximum"].as_u64() == Some(total))
        {
            return Err(Problem::bad(
                "Distribuisci tutti i proiettili fra i bersagli dichiarati.",
            ));
        }
    }
    for (index, target) in selection.targets.iter().enumerate() {
        if selection.targets[..index].contains(target) {
            return Err(Problem::bad("Lo stesso bersaglio compare più volte."));
        }
        let row = match target {
            Target::Caster => json!({"kind":"self","name":"Sé stesso"}),
            Target::Creature { id } | Target::Person { id } => {
                let kind = if matches!(target, Target::Person { .. }) {
                    "person"
                } else {
                    "creature"
                };
                opts.targets
                    .iter()
                    .find(|r| {
                        r["kind"] == kind
                            && r["id"] == id.to_string()
                            && (option.target_usage.is_some() || r["tracked"] != true)
                    })
                    .cloned()
                    .ok_or_else(Problem::missing)?
            }
            Target::Object { id } => {
                if !identification
                    && (opts.data.get("objectToCreature").is_none() || selection.targets.len() != 1)
                {
                    return Err(Problem::bad(
                        "Seleziona un solo oggetto per questa trasformazione.",
                    ));
                }
                opts.targets
                    .iter()
                    .find(|row| row["kind"] == "object" && row["id"] == id.to_string())
                    .cloned()
                    .ok_or_else(Problem::missing)?
            }
            Target::Description { text } | Target::Area { text } => {
                if text.trim().is_empty()
                    || text.chars().count() > 500
                    || text.chars().any(|c| c.is_control())
                {
                    return Err(Problem::bad(
                        "Descrivi il bersaglio o l’area in 1–500 caratteri.",
                    ));
                }
                json!({"kind":if matches!(target,Target::Area{..}){"area"}else{"description"},"name":text.trim()})
            }
        };
        targets.push(row);
    }
    let target_check = target_usage::preview(
        tx,
        sheet,
        actor,
        combat.as_deref(),
        &option,
        selection,
        &opts.tracked_targets,
        &mut missing,
    )
    .await?;
    let beast = match opts.form {
        CastingForm::AcquiredBeast(_) => true,
        CastingForm::Ordinary => selection.attestations.wild_shape,
        CastingForm::Prohibited => false,
    };
    components::apply_exceptions(&mut option, selection, beast, &mut missing);
    if option.components["material"].is_null() {
        option.required_focus = None;
    }
    let attest = &selection.attestations;
    if option.components["verbal"] == true && !attest.voice {
        missing.push("Conferma la disponibilità della voce.");
    }
    let occupied_ok = attest.occupied_by_weapon_or_shield
        && option.components["material"].is_null()
        && option
            .component_exceptions
            .iter()
            .any(|e| e == "somaticWithOccupiedHands");
    if (option.components["somatic"] == true || !option.components["material"].is_null())
        && !attest.hands
        && !occupied_ok
    {
        missing.push("Conferma l’uso delle mani per le componenti richieste.");
    }
    let material = &option.components["material"];
    materials::validate_created(
        tx,
        campaign,
        actor,
        material,
        selection,
        option.required_focus.is_some(),
    )
    .await?;
    let created = selection.created_material.as_ref();
    let mut material_cost = None;
    if selection.consume_optional_material && material["optionalConsumption"] != true {
        return Err(Problem::bad(
            "Questa componente non prevede un consumo opzionale.",
        ));
    }
    let consume = if material["optionalConsumption"] == true {
        selection.consume_optional_material
    } else {
        material["consumed"] == true
    };
    let timing = material["consumptionTiming"].as_str();
    if attest.sequence_complete && timing != Some("sequenceCompletion") {
        return Err(Problem::bad(
            "Questa componente non prevede una sequenza di lanci.",
        ));
    }
    let deferred = consume && matches!(timing, Some("effectEnd" | "laterUse"));
    let pay_at_cast =
        consume && !deferred && (timing != Some("sequenceCompletion") || attest.sequence_complete);
    let quantity = material["quantity"].as_i64().unwrap_or(1);
    let deferred_material = (deferred && created.is_none()).then(|| {
        json!({"status":"pending","timing":timing,"quantity":quantity,
        "fromInventory":selection.material_id.is_some()})
    });
    let (mut material_costs, material_breakdown) = materials::bundle(
        material,
        selection,
        sheet.character_id,
        &opts.material_part_items,
        created.and_then(|m| m.part_index),
        &mut missing,
    )?;
    if selection.material_id.is_some() && material.is_null() {
        return Err(Problem::bad("Questa modalità non richiede un materiale."));
    }
    if selection.focus_id.is_some()
        && option.required_focus.is_none()
        && (material.is_null()
            || material.get("cost").is_some()
            || consume
            || selection.material_id.is_some())
    {
        return Err(Problem::bad(
            "La modalità selezionata non consente questa sostituzione.",
        ));
    }
    if let Some(id) = selection.focus_id {
        let focus = option
            .focuses
            .iter()
            .find(|f| f["id"] == id.to_string())
            .ok_or_else(Problem::missing)?;
        if focus["proof"] == "toolProficiency" && !attest.tool_proficiency {
            missing.push("Attesta la competenza con lo strumento impugnato.");
        }
        if focus["proof"] == "ownFocusWork" && !attest.own_focus_work {
            missing.push("Attesta che l’esemplare proviene dalla tua capacità acquisita.");
        }
    } else if option.required_focus.is_some() {
        missing.push("Seleziona lo strumento richiesto da questa fonte.");
    }
    let substitutes = selection.focus_id.is_some() && material.get("cost").is_none() && !consume;
    if let Some(id) = selection.material_id {
        let row = opts
            .materials
            .iter()
            .find(|r| r["id"] == id.to_string())
            .ok_or_else(Problem::missing)?;
        if row["quantity"].as_i64().unwrap_or(0) < quantity {
            missing.push("Quantità della componente insufficiente.");
        }
        if material.get("cost").is_some() {
            match row["meetsValue"].as_bool() {
                Some(false) => {
                    missing.push("Il materiale non raggiunge il valore minimo richiesto.")
                }
                None if !attest.material => {
                    missing.push("Attesta il valore del materiale secondo la fonte.")
                }
                _ => {}
            }
        }
        if pay_at_cast {
            material_cost = Some((id, quantity));
        }
    } else if !material.is_null()
        && created.is_none()
        && material.get("parts").is_none()
        && !substitutes
        && (opts.materials_required || !attest.material)
    {
        missing.push(if opts.materials_required {
            "Seleziona il materiale richiesto nell’inventario."
        } else {
            "Attesta il materiale specificato, il valore e l’eventuale consumo al tavolo."
        });
    }
    // A guided sheet pins the core rules with its original evaluation.
    // Historical and transcribed sheets may only have their pinned casting source.
    let core_edition = core_edition(&sheet.report, option.edition);
    let mut payment = Value::Null;
    let mut turn = None;
    if let Some(window) = combat.as_deref_mut() {
        if let Some((encounter, index)) = window.casting_boundary() {
            let facts = TurnCast {
                leveled: option.level > 0,
                quickened_revised,
                slot: matches!(option.mode, Mode::Slot | Mode::Pact),
                bonus_action: option.turn_pool() == Some("bonusAction"),
                action_cantrip: option.mode == Mode::Cantrip
                    && option.turn_pool() == Some("action")
                    && option.casting_time["amount"] == 1,
            };
            let previous:Vec<DbJson<TurnCast>>=sqlx::query_scalar("SELECT turn_cast FROM grimoria.magic_casts WHERE encounter_id=$1 AND turn_number=$2 AND character_id=$3 AND turn_cast IS NOT NULL")
                .bind(encounter).bind(index).bind(sheet.character_id).fetch_all(&mut **tx).await?;
            if !facts.permitted(
                core_edition,
                &previous.into_iter().map(|r| r.0).collect::<Vec<_>>(),
            ) {
                missing.push(
                    "I lanci già effettuati in questo turno impediscono il lancio selezionato.",
                );
            }
            turn = Some((encounter, index, facts));
            if let Some(pool) = selected_pool(&option, selection)? {
                payment = window
                    .spell_payment(tx, campaign, actor, pool, selection.recorded_action, false)
                    .await?;
                if let Some(id) = selection.recorded_action {
                    if payment["recorded"] != id.to_string() {
                        missing
                            .push("L’azione registrata non è più disponibile per l’associazione.");
                    }
                } else if payment["available"] != true {
                    missing.push("La disponibilità del turno è esaurita.");
                }
            }
        } else {
            missing.push("Il combattimento non consente il lancio in questo momento.");
        }
    } else if selection.recorded_action.is_some() || selection.turn_pool.is_some() {
        return Err(Problem::bad("Il turno associato non è disponibile."));
    }
    if option.turn_pool() == Some("reaction")
        && selection.reaction_id.is_none()
        && !attest.table_turn
    {
        missing.push("Attesta l’evento e la disponibilità della reazione al tavolo.");
    }
    let concentration = concentration::current(tx, campaign, sheet.character_id).await?;
    let restrictions = crate::platform::game::effects::casting_restrictions(&sheet.state)?;
    if restrictions.verbal_unavailable && option.components["verbal"] == true {
        missing.push("La voce non è disponibile per la componente richiesta.");
    }
    let check = checks::restriction(
        restrictions.classic_slow,
        restrictions.revised_slow,
        &option,
        concentration,
    );
    let requires_continuous_casting = option.requires_continuous_casting();
    let long_casting = requires_continuous_casting.then(|| {
        json!({"canBegin":missing.is_empty() && combat.as_deref().is_none_or(|window| window.own_cast_round().is_some()),
                "replacesConcentration":concentration.is_some()})
    });
    if option.mode == Mode::Ritual && !attest.ritual_time {
        missing.push("Attesta il tempo aggiuntivo del rituale.");
    } else if option.mode != Mode::Ritual
        && option.requires_casting_time_attestation
        && !attest.casting_time
    {
        missing.push("Conferma di aver completato il tempo di lancio al tavolo.");
    }
    if let Some((id, quantity)) = material_cost {
        material_costs.insert(id, quantity);
    }
    let ready = missing.is_empty();
    let mut view = json!({"coreEdition":core_edition,"deferredMaterial":deferred_material,"longCasting":long_casting,"castingCheck":check,"metamagic":meta,"metamagicEffect":alteration,"metamagicPayments":extra_cost,"postRollOptions":post_roll,"option":option,"targets":targets,"missing":missing,"ready":ready,"payment":payment,
        "materialBreakdown":material_breakdown,"materialCost":material_cost.map(|(id,quantity)|json!({"id":id,"quantity":quantity})),
        "expectedTurn":combat.as_deref().map(AbilityCombat::turn),"concentrationId":concentration,
        "replacesConcentration":(option.concentration || requires_continuous_casting) && concentration.is_some(),
        "revision":sheet.revision});
    if identification {
        view["spellIdentification"] = Value::Bool(true);
    }
    if let Some(created) = created {
        view["createdMaterial"] = json!(created);
    }
    if let Some(variant) = summon_variant {
        view["summonVariant"] = variant.clone();
    }
    Ok(Preview {
        view,
        core_edition,
        option,
        extra_cost,
        target_check,
        save_advantage,
        release: opts.spell_release,
        material_costs,
        turn,
        concentration,
        ready,
        fails_with_created_material: created.is_some(),
    })
}

pub(super) fn selected_pool<'a>(
    option: &OptionView,
    selection: &'a Selection,
) -> Result<Option<&'a str>> {
    let required = if option.requires_continuous_casting() {
        Some("action")
    } else {
        option.turn_pool()
    };
    match (required, selection.turn_pool.as_deref()) {
        (Some("action"), Some("actionSurge")) => Ok(Some("actionSurge")),
        (Some(required), Some(actual)) if actual == required => Ok(Some(actual)),
        (None, None) if selection.recorded_action.is_some() => Err(Problem::bad(
            "Questo tempo di lancio non usa una disponibilità del turno.",
        )),
        (required, None) => Ok(required),
        _ => Err(Problem::bad(
            "Questa disponibilità non corrisponde al tempo di lancio.",
        )),
    }
}
