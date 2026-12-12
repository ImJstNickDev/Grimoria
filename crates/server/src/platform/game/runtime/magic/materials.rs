//! Resolve only the material references pinned by this spell. Missing physical facts
//! remain individual table attestations, including when a casting has several recipients.
use super::*;

pub(super) struct InventoryMaterials<'a, 't> {
    pub tx: &'a mut Tx<'t>,
    pub campaign: Uuid,
    pub actor: &'a GameActor,
    pub inventory: &'a equipment::SheetItems,
    pub release: Uuid,
    pub spell_id: &'a str,
}

impl InventoryMaterials<'_, '_> {
    pub async fn candidates(&mut self, material: &Value, path: &str) -> Result<Vec<Value>> {
        if material.get("item").is_none() {
            return Ok(Vec::new());
        }
        // Compare values only when both definitions pin the same currency. Numeric
        // arithmetic preserves the existing fractional-coin contract.
        let (pack_id,pack_version,revision,entry_id,meets_value):(String,String,i32,String,Option<bool>) =
            sqlx::query_as("SELECT mat.pack_id,mat.version,mat.revision,mat.entry_id,
            CASE WHEN $6::text::numeric IS NULL THEN true
                 WHEN (a.target_release_id,a.target_entry_id)=(b.target_release_id,b.target_entry_id)
                 THEN (mat.entry#>>'{data,cost,amount}')::numeric * $5::integer >= $6::text::numeric END
            FROM grimoria.catalog_relations r JOIN grimoria.catalog_entry_details mat
              ON mat.release_id=r.target_release_id AND mat.entry_id=r.target_entry_id
            LEFT JOIN grimoria.catalog_relations a ON a.release_id=r.release_id AND a.entry_id=r.entry_id AND a.kind=$4
            LEFT JOIN grimoria.catalog_relations b ON b.release_id=mat.release_id AND b.entry_id=mat.entry_id AND b.kind='/cost/currency/target'
            WHERE r.release_id=$1 AND r.entry_id=$2 AND r.kind=$3")
            .bind(self.release).bind(self.spell_id).bind(format!("{path}/item/target"))
            .bind(format!("{path}/cost/currency/target")).bind(material["quantity"].as_i64().unwrap_or(1) as i32)
            .bind(material["cost"]["amount"].as_number().map(ToString::to_string)).fetch_one(&mut **self.tx).await?;
        let wanted = EntryRef {
            pack_id,
            pack_version,
            revision,
            entry_id,
        };
        let mut rows = Vec::new();
        for item in self.inventory.owned() {
            if resources::read_reference(&item.definition["reference"]).as_ref() != Some(&wanted)
                || !inventory::definition_visible(self.tx, self.campaign, self.actor, item).await?
                || !inventory::has_property_access(
                    self.tx,
                    self.campaign,
                    self.actor,
                    item,
                    inventory::Field::Reference,
                )
                .await?
            {
                continue;
            }
            let view = inventory::view_item(self.tx, self.campaign, self.actor, item).await?;
            let valuation = if inventory::has_property_access(
                self.tx,
                self.campaign,
                self.actor,
                item,
                inventory::Field::Mechanics,
            )
            .await?
            {
                meets_value
            } else {
                None
            };
            rows.push(json!({"id":item.id,"quantity":item.quantity,"name":view["name"],"meetsValue":valuation}));
        }
        Ok(rows)
    }
}

pub(super) fn bundle(
    material: &Value,
    selection: &Selection,
    character: Uuid,
    inventory: &[Vec<Value>],
    created_part: Option<usize>,
    missing: &mut Vec<&'static str>,
) -> Result<(BTreeMap<Uuid, i64>, Vec<Value>)> {
    let parts = material["parts"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let mut costs = BTreeMap::<Uuid, i64>::new();
    let mut breakdown = Vec::new();
    let mut answers = BTreeMap::new();
    for answer in &selection.material_parts {
        if answer.index >= parts.len() || answers.insert(answer.index, answer).is_some() {
            return Err(Problem::bad(
                "Parte materiale sconosciuta o dichiarata due volte.",
            ));
        }
    }
    if parts.is_empty() {
        return Ok((costs, breakdown));
    }
    if selection.material_id.is_some() {
        return Err(Problem::bad(
            "Seleziona separatamente le componenti richieste.",
        ));
    }
    if let Some(index) = created_part
        && (index >= parts.len() || answers.contains_key(&index))
    {
        return Err(Problem::bad(
            "Scegli una sola origine per la componente creata.",
        ));
    }
    let mut recipients = 1;
    if material["perRecipientIncludingCaster"] == true {
        for target in &selection.targets {
            match target {
                Target::Caster => {}
                Target::Person { id } if *id == character => {}
                Target::Area { .. } => {
                    return Err(Problem::bad(
                        "Indica separatamente ogni destinatario delle componenti.",
                    ));
                }
                _ => recipients += 1,
            }
        }
    }
    let mut required = BTreeMap::<Uuid, i64>::new();
    for (index, part) in parts.iter().enumerate() {
        let answer = answers.get(&index);
        let id = answer.and_then(|a| a.item_id);
        let attested = answer.is_some_and(|a| a.attested);
        let quantity = part["quantity"].as_i64().unwrap_or(1) * recipients;
        let consumed = part["consumed"] != false;
        if let Some(id) = id {
            let item = inventory
                .get(index)
                .and_then(|rows| rows.iter().find(|r| r["id"] == id.to_string()))
                .ok_or_else(Problem::missing)?;
            let total = required.entry(id).or_default();
            *total += quantity;
            if *total > item["quantity"].as_i64().unwrap_or(0) {
                missing.push("Quantità insufficiente per tutti i destinatari.");
            }
            if consumed {
                *costs.entry(id).or_default() += quantity;
            }
            if part.get("cost").is_some() {
                match item["meetsValue"].as_bool() {
                    Some(false) => missing.push("Una parte non raggiunge il valore richiesto."),
                    None if !attested => missing.push("Attesta il valore della singola parte."),
                    _ => {}
                }
            }
        } else if created_part != Some(index) {
            if part.get("item").is_some() {
                missing.push("Seleziona l’esemplare richiesto per ciascuna parte.");
            } else if !attested {
                missing.push("Attesta ogni parte per tutti i destinatari.");
            }
        }
        breakdown.push(
            json!({"index":index,"description":part["description"],"quantity":quantity,
            "recipients":recipients,"fromInventory":id.is_some(),"consumed":consumed}),
        );
    }
    Ok((costs, breakdown))
}

pub(super) async fn validate_created(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    material: &Value,
    selection: &Selection,
    requires_focus: bool,
) -> Result<()> {
    let Some(created) = &selection.created_material else {
        return Ok(());
    };
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    let composite = material["parts"].is_array();
    if material.is_null()
        || composite != created.part_index.is_some()
        || selection.material_id.is_some()
        || (selection.focus_id.is_some() && !requires_focus)
        || !created.attested
    {
        return Err(Problem::bad(
            "Attesta l’oggetto creato come origine della componente materiale effettivamente usata.",
        ));
    }
    crate::platform::combat::validate_created_spell_material(
        tx,
        campaign,
        actor,
        created.object_id,
        created.object_revision,
    )
    .await
}
