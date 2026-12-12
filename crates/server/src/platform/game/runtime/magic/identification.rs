use super::*;

pub(super) fn unattested(value: &bool) -> bool {
    !*value
}

pub(super) fn enabled(data: &Value) -> bool {
    data["spellIdentification"]["version"] == 1
        && data["spellIdentification"]["contact"] == "throughoutCasting"
        && data["spellIdentification"]["itemFacts"] == "attunementAndCharges"
}

pub(super) async fn finish(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &LockedSheet,
    operation: &CastCommand,
    selection: &Selection,
    preview: &mut Value,
) -> Result<()> {
    let attested = matches!(
        operation,
        CastCommand::Confirm {
            contact_throughout: true,
            ..
        } | CastCommand::FinishLongCast {
            contact_throughout: true,
            ..
        } | CastCommand::FinishDelayed {
            contact_throughout: true,
            ..
        }
    );
    if !attested {
        return Err(Problem::bad(
            "Conferma il contatto con il bersaglio per tutto il lancio.",
        ));
    }
    let outcome = if let [Target::Object { id }] = selection.targets.as_slice() {
        let revision = preview["targets"][0]["revision"]
            .as_i64()
            .and_then(|value| i32::try_from(value).ok())
            .ok_or_else(Problem::internal)?;
        inventory::identification::facts(tx, campaign, actor, sheet.character_id, *id, revision)
            .await?
    } else {
        json!({"status":"tableAdjudication"})
    };
    preview["identifiedItem"] = outcome;
    Ok(())
}
