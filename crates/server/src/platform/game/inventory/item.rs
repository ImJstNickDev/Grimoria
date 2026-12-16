use std::collections::BTreeSet;

use grimoria_compendium::builder::EntryRef;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::types::Json as DbJson;
use time::OffsetDateTime;
use uuid::Uuid;

use super::{GameActor, Problem, Result, Tx, equipment, quantity};
use crate::platform::{
    catalog::transcribed_item::{PossessionDefinition, Publication, publish_possession},
    equipment_errata::EquipmentRule,
};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::platform) struct ItemInput {
    pub name: Option<String>,
    pub description: Option<String>,
    pub reference: Option<EntryRef>,
    pub mechanics: Option<Value>,
    pub initial_charges: Option<u32>,
    #[serde(default)]
    pub secrets: Vec<SecretInput>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::platform) struct SecretInput {
    pub field: Field,
    pub label: String,
    pub value: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform) enum Field {
    Text,
    Name,
    Description,
    Reference,
    Mechanics,
    Charges,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Secret {
    pub(super) id: Uuid,
    pub(super) field: Field,
    pub(super) label: String,
    pub(super) value: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    catalog_label: Option<bool>,
}

#[derive(sqlx::FromRow)]
pub(in crate::platform) struct Item {
    pub id: Uuid,
    pub character_id: Option<Uuid>,
    pub deposit_id: Option<Uuid>,
    pub quantity: i64,
    pub revision: i32,
    pub definition: Value,
    pub runtime: Value,
    pub secrets: Value,
    pub acquired_at: OffsetDateTime,
}

impl Item {
    pub(super) fn secret_rows(&self) -> Result<Vec<Secret>> {
        serde_json::from_value(self.secrets.clone()).map_err(|_| Problem::internal())
    }

    pub(in crate::platform::game) fn refresh_catalog_labels(
        &self,
        previous_names: &[String],
        previous_descriptions: &[String],
        name: &str,
        description: &str,
    ) -> Result<Value> {
        let mut secrets = self.secret_rows()?;
        for secret in &mut secrets {
            let (label, previous, replacement) = match secret.field {
                Field::Name => ("Nome identificato", previous_names, name),
                Field::Description => (
                    "Descrizione identificata",
                    previous_descriptions,
                    description,
                ),
                _ => continue,
            };
            // Legacy inventory rows stored catalog labels without explicit provenance.
            let catalog_label = secret.catalog_label.unwrap_or_else(|| {
                secret.label == label
                    && secret
                        .value
                        .as_ref()
                        .is_some_and(|value| previous.contains(value))
            });
            if catalog_label {
                secret.value = Some(replacement.to_owned());
                secret.catalog_label = Some(true);
            }
        }
        serde_json::to_value(secrets).map_err(|_| Problem::internal())
    }

    pub(super) fn public_name(&self) -> &str {
        self.definition
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("Oggetto")
    }

    pub(super) fn matches(&self, revision: i32) -> Result<()> {
        super::check_revision(revision, self.revision)
    }
}

impl ItemInput {
    pub(super) fn validate(&self) -> Result<()> {
        if let Some(name) = &self.name {
            validate_text(name, 1, 160, "Controlla il nome dell’oggetto.")?;
        } else if self.reference.is_none() {
            return Err(Problem::bad(
                "Indica il nome o la definizione dell’oggetto.",
            ));
        }
        if let Some(description) = &self.description {
            validate_text(
                description,
                0,
                4_000,
                "Controlla la descrizione dell’oggetto.",
            )?;
        }
        if self.secrets.len() > 40 {
            return Err(Problem::bad(
                "Sono consentite al massimo 40 proprietà riservate per oggetto.",
            ));
        }
        let mut fields = BTreeSet::new();
        for secret in &self.secrets {
            validate_text(
                &secret.label,
                1,
                100,
                "Controlla il titolo della proprietà.",
            )?;
            if !matches!(secret.field, Field::Text) && !fields.insert(secret.field) {
                return Err(Problem::bad(
                    "Lo stesso campo ha più di una proprietà riservata.",
                ));
            }
            if matches!(secret.field, Field::Text | Field::Name | Field::Description) {
                let max = if secret.field == Field::Name {
                    160
                } else {
                    4_000
                };
                validate_text(
                    secret.value.as_deref().unwrap_or_default(),
                    1,
                    max,
                    "Controlla il valore della proprietà.",
                )?;
            } else if secret.value.is_some() {
                return Err(Problem::bad(
                    "Il valore riservato è già definito sull’oggetto.",
                ));
            }
        }
        if let Some(mechanics) = &self.mechanics {
            equipment::validate_custom_mechanics(mechanics)?;
        }
        Ok(())
    }
}

pub(super) fn validate_text(value: &str, min: usize, max: usize, message: &str) -> Result<()> {
    if !(min..=max).contains(&value.trim().chars().count()) {
        return Err(Problem::bad(message));
    }
    Ok(())
}

#[derive(sqlx::FromRow)]
pub(super) struct CatalogDefinition {
    release_id: Uuid,
    kind: String,
    data: Value,
    name: String,
    description: String,
    public: bool,
}

pub(super) async fn catalog_definition(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    reference: &EntryRef,
) -> Result<CatalogDefinition> {
    catalog_definition_at(tx, campaign, actor, reference, None).await
}

async fn catalog_definition_at(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    reference: &EntryRef,
    release: Option<Uuid>,
) -> Result<CatalogDefinition> {
    let revision = i32::try_from(reference.revision).map_err(|_| Problem::missing())?;
    let catalog: CatalogDefinition = sqlx::query_as(
        "SELECT e.release_id, e.kind, COALESCE(e.entry->'data', '{}'::jsonb) AS data,
                 tr.summary->>'name' AS name, tr.description,
                 e.visibility = 'public' AS public
         FROM grimoria.catalog_entry_details e
         JOIN grimoria.catalog_releases r ON r.id=e.release_id
         CROSS JOIN LATERAL grimoria.catalog_localized_entry(e.release_id,e.entry_id,
            COALESCE((SELECT language FROM grimoria.catalog_language_preferences WHERE account_id=$2),'it')) tr
         WHERE e.pack_id=$3 AND e.version=$4 AND e.entry_id=$5 AND e.revision=$6
           AND ($8::uuid IS NULL OR e.release_id=$8)
           AND NOT e.operational
           AND e.kind IN ('item','equipment','weapon','armor','shield','magic-item','currency')
           AND CASE WHEN $8::uuid IS NOT NULL THEN
                 grimoria.catalog_dependency_visible($1,$2,$7,e.release_id,e.entry_id,e.visibility,true)
               ELSE (r.campaign_id=$1 OR (r.campaign_id IS NULL AND EXISTS (
                 SELECT FROM grimoria.campaign_catalog_entries p
                 WHERE p.campaign_id=$1 AND p.release_id=e.release_id AND p.entry_id=e.entry_id
               ))) AND grimoria.catalog_entry_visible($1,$2,$7,e.release_id,e.entry_id,e.visibility)
               END
         ORDER BY r.campaign_id NULLS LAST LIMIT 1",
    )
    .bind(campaign)
    .bind(actor.account_id)
    .bind(&reference.pack_id)
    .bind(&reference.pack_version)
    .bind(&reference.entry_id)
    .bind(revision)
    .bind(actor.is_dm)
    .bind(release)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(Problem::missing)?;
    if grimoria_compendium::semantic::requires_concrete_variant(&catalog.data)
        || EquipmentRule::for_entry(
            &reference.pack_id,
            &reference.pack_version,
            &reference.entry_id,
            revision,
        )
        .is_some_and(EquipmentRule::requires_concrete_variant)
    {
        return Err(Problem::conflict(
            "Scegli una variante concreta di questo oggetto.",
        ));
    }
    Ok(catalog)
}

pub(super) struct PreparedItem {
    definition: Value,
    runtime: Value,
    secrets: Vec<Secret>,
}

impl PreparedItem {
    pub(super) fn public_name(&self) -> &str {
        self.definition["name"].as_str().unwrap_or("Oggetto")
    }

    pub(super) fn batches(&self, count: i64) -> i64 {
        if equipment::requires_instance(&self.definition, &self.runtime) {
            count
        } else {
            1
        }
    }

    pub(super) fn remember_package(
        &mut self,
        item: Uuid,
        release: Uuid,
        source: &EntryRef,
        path: &str,
    ) {
        self.definition["packageOrigin"] = json!({
            "itemId":item,"releaseId":release,"reference":source,"path":path,
        });
    }
}

pub(super) async fn prepare(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    input: &ItemInput,
) -> Result<PreparedItem> {
    prepare_at(tx, campaign, actor, input, None).await
}

pub(super) async fn prepare_component(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    reference: EntryRef,
    release: Uuid,
) -> Result<PreparedItem> {
    let input = ItemInput {
        name: None,
        description: None,
        reference: Some(reference),
        mechanics: None,
        initial_charges: None,
        secrets: Vec::new(),
    };
    let prepared = prepare_at(tx, campaign, actor, &input, Some(release)).await?;
    crate::platform::catalog::provenance::ensure_snapshot(tx, campaign, &prepared.definition)
        .await?;
    Ok(prepared)
}

async fn prepare_at(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    input: &ItemInput,
    release: Option<Uuid>,
) -> Result<PreparedItem> {
    input.validate()?;
    let mut secrets: Vec<Secret> = input
        .secrets
        .iter()
        .map(|secret| Secret {
            id: Uuid::new_v4(),
            field: secret.field,
            label: secret.label.trim().into(),
            value: secret.value.as_ref().map(|text| text.trim().into()),
            catalog_label: matches!(secret.field, Field::Name | Field::Description)
                .then_some(false),
        })
        .collect();
    let mut name = input
        .name
        .as_deref()
        .map(str::trim)
        .unwrap_or_default()
        .to_owned();
    let mut description = input
        .description
        .as_deref()
        .map(str::trim)
        .unwrap_or_default()
        .to_owned();
    let mut mechanics = input.mechanics.clone();
    if let Some(reference) = &input.reference {
        let catalog = catalog_definition_at(tx, campaign, actor, reference, release).await?;
        if name.is_empty() {
            name = if secrets.iter().any(|secret| secret.field == Field::Name) {
                "Oggetto non identificato".into()
            } else {
                catalog.name.clone()
            };
        }
        if input.description.is_none() {
            description = catalog.description.clone();
        }
        if mechanics.is_none() {
            mechanics = Some(
                equipment::catalog_mechanics(
                    tx,
                    campaign,
                    catalog.release_id,
                    &reference.entry_id,
                    &catalog.kind,
                    catalog.data,
                )
                .await?,
            );
        }
        if !catalog.public {
            if input.name.is_none() {
                add_secret(
                    &mut secrets,
                    Field::Name,
                    "Nome identificato",
                    Some(catalog.name),
                );
                name = "Oggetto non identificato".into();
            }
            if input.description.is_none() && !description.is_empty() {
                add_secret(
                    &mut secrets,
                    Field::Description,
                    "Descrizione identificata",
                    Some(description),
                );
                description = String::new();
            }
            add_secret(
                &mut secrets,
                Field::Reference,
                "Definizione del Compendium",
                None,
            );
            add_secret(&mut secrets, Field::Mechanics, "Proprietà meccaniche", None);
            let privileged = mechanics
                .as_ref()
                .map(|mechanics| {
                    equipment::initial_runtime(
                        &json!({"reference":reference,"mechanics":mechanics}),
                    )
                })
                .transpose()?;
            if privileged
                .as_ref()
                .and_then(|state| state.get("charges"))
                .is_some()
            {
                add_secret(&mut secrets, Field::Charges, "Cariche", None);
            }
        }
    }
    let mut definition = json!({"name": name, "description": description,
        "customName": input.name.is_some() || secrets.iter().any(|secret| secret.field == Field::Name),
        "customDescription": input.description.is_some() || secrets.iter().any(|secret| secret.field == Field::Description),
    });
    if let Some(reference) = &input.reference {
        definition["reference"] = json!(reference);
    }
    if let Some(mechanics) = mechanics {
        definition["mechanics"] = mechanics;
    }
    let mut runtime = equipment::initial_runtime(&definition)?;
    if let Some(current) = input.initial_charges {
        let maximum = runtime.pointer("/charges/maximum").and_then(Value::as_u64);
        if !maximum.is_some_and(|maximum| u64::from(current) <= maximum) {
            return Err(Problem::bad(
                "Le cariche iniziali devono rientrare nel massimo della definizione.",
            ));
        }
        runtime["charges"]["current"] = json!(current);
    }
    Ok(PreparedItem {
        definition,
        runtime,
        secrets,
    })
}

fn add_secret(secrets: &mut Vec<Secret>, field: Field, label: &str, value: Option<String>) {
    if !secrets.iter().any(|secret| secret.field == field) {
        secrets.push(Secret {
            id: Uuid::new_v4(),
            field,
            label: label.into(),
            value,
            catalog_label: matches!(field, Field::Name | Field::Description).then_some(true),
        });
    }
}

#[derive(Clone, Copy)]
pub(super) enum Location {
    Character(Uuid),
    Deposit(Uuid),
}

impl Location {
    fn ids(self) -> (Option<Uuid>, Option<Uuid>) {
        match self {
            Self::Character(id) => (Some(id), None),
            Self::Deposit(id) => (None, Some(id)),
        }
    }
}

pub(super) async fn insert(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    location: Location,
    requested: i64,
    prepared: &PreparedItem,
) -> Result<Vec<Uuid>> {
    quantity(requested)?;
    let batches = prepared.batches(requested);
    if batches > 1_000 {
        return Err(Problem::bad(
            "Puoi creare fino a 1000 esemplari individuali per assegnatario.",
        ));
    }
    let count = requested / batches;
    let ids = (0..batches).map(|_| Uuid::new_v4()).collect::<Vec<_>>();
    let (character, deposit) = location.ids();
    sqlx::query(
        "INSERT INTO grimoria.inventory_items
             (id,campaign_id,character_id,deposit_id,quantity,definition,runtime,secrets)
         SELECT id,$1,$2,$3,$4,$5,$6,$7 FROM unnest($8::uuid[]) AS u(id)",
    )
    .bind(campaign)
    .bind(character)
    .bind(deposit)
    .bind(count)
    .bind(&prepared.definition)
    .bind(&prepared.runtime)
    .bind(DbJson(&prepared.secrets))
    .bind(&ids)
    .execute(&mut **tx)
    .await?;
    Ok(ids)
}

pub(in crate::platform) async fn items(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
) -> Result<Vec<Item>> {
    Ok(sqlx::query_as(
        "SELECT id,character_id,deposit_id,quantity,revision,definition,runtime,secrets,acquired_at
         FROM grimoria.inventory_items WHERE campaign_id=$1 AND character_id=$2 AND quantity>0
         ORDER BY acquired_at,id",
    )
    .bind(campaign)
    .bind(character)
    .fetch_all(&mut **tx)
    .await?)
}

pub(super) async fn in_deposit(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    deposit: Uuid,
) -> Result<Vec<Item>> {
    Ok(sqlx::query_as(
        "SELECT id,character_id,deposit_id,quantity,revision,definition,runtime,secrets,acquired_at
         FROM grimoria.inventory_items i WHERE campaign_id=$1 AND deposit_id=$2 AND quantity>0
           AND NOT EXISTS (SELECT FROM grimoria.combat_summons s
              WHERE s.campaign_id=i.campaign_id AND s.transformed_item_id=i.id AND s.ended_at IS NULL)
         ORDER BY acquired_at,id",
    )
    .bind(campaign)
    .bind(deposit)
    .fetch_all(&mut **tx)
    .await?)
}

pub(super) async fn load(tx: &mut Tx<'_>, campaign: Uuid, id: Uuid) -> Result<Item> {
    sqlx::query_as(
        "SELECT id,character_id,deposit_id,quantity,revision,definition,runtime,secrets,acquired_at
         FROM grimoria.inventory_items WHERE campaign_id=$1 AND id=$2",
    )
    .bind(campaign)
    .bind(id)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(Problem::missing)
}

pub(in crate::platform) async fn owned(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    id: Uuid,
    revision: i32,
) -> Result<Item> {
    let item = load(tx, campaign, id).await?;
    if item.character_id != Some(character) || item.quantity == 0 {
        return Err(Problem::missing());
    }
    item.matches(revision)?;
    Ok(item)
}

pub(super) async fn move_item(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    item: &Item,
    count: i64,
    target: Location,
) -> Result<Uuid> {
    if item.deposit_id.is_some() {
        super::object_form::require_available(tx, campaign, item.id).await?;
    }
    quantity(count)?;
    if item.quantity < count {
        return Err(Problem::conflict("La quantità disponibile è cambiata."));
    }
    if matches!(target, Location::Character(_)) {
        let provenance = if item.definition.pointer("/mechanics/releaseId").is_some() {
            &item.definition["mechanics"]
        } else {
            &item.definition
        };
        crate::platform::catalog::provenance::ensure_snapshot(tx, campaign, provenance).await?;
    }
    let mut runtime = item.runtime.clone();
    if let Some(fields) = runtime.as_object_mut() {
        fields.remove("equipped");
        fields.remove("attuned");
        fields.remove("attunementGateOverride");
        fields.remove("sentientControl");
    }
    let (character, deposit) = target.ids();
    if count == item.quantity {
        sqlx::query(
            "UPDATE grimoria.inventory_items
             SET character_id=$3,deposit_id=$4,runtime=$5,revision=revision+1,acquired_at=clock_timestamp()
             WHERE campaign_id=$1 AND id=$2",
        )
        .bind(campaign).bind(item.id).bind(character).bind(deposit).bind(runtime)
        .execute(&mut **tx).await?;
        return Ok(item.id);
    }
    if equipment::requires_instance(&item.definition, &item.runtime) {
        return Err(Problem::conflict(
            "Questo esemplare deve essere trasferito intero.",
        ));
    }
    set_quantity(tx, campaign, item, item.quantity - count).await?;
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO grimoria.inventory_items
             (id,campaign_id,character_id,deposit_id,quantity,definition,runtime,secrets)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8)",
    )
    .bind(id)
    .bind(campaign)
    .bind(character)
    .bind(deposit)
    .bind(count)
    .bind(&item.definition)
    .bind(runtime)
    .bind(&item.secrets)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "INSERT INTO grimoria.inventory_item_revelations (campaign_id,item_id,property_id,character_id,joined_at)
         SELECT campaign_id,$3,property_id,character_id,joined_at
         FROM grimoria.inventory_item_revelations WHERE campaign_id=$1 AND item_id=$2",
    )
    .bind(campaign).bind(item.id).bind(id).execute(&mut **tx).await?;
    Ok(id)
}

pub(super) fn authorize_transfer(actor: &super::GameActor, item: &Item) -> Result<()> {
    if !actor.is_dm
        && item.character_id.is_some_and(|character| {
            super::super::runtime::prevents_voluntary_detuning(item, character)
        })
    {
        return Err(Problem::conflict(
            "Il Dungeon Master deve confermare il trasferimento di questo esemplare.",
        ));
    }
    Ok(())
}

pub(super) async fn set_quantity(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    item: &Item,
    count: i64,
) -> Result<()> {
    sqlx::query(
        "UPDATE grimoria.inventory_items SET quantity=$3, revision=revision+1,
            runtime=CASE WHEN $3=0 THEN runtime-'equipped'-'attuned'-'sentientControl' ELSE runtime END
         WHERE campaign_id=$1 AND id=$2",
    )
    .bind(campaign)
    .bind(item.id)
    .bind(count)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub(super) async fn save_definition(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    character: Uuid,
    item: &Item,
) -> Result<Value> {
    if item
        .definition
        .get("reference")
        .is_some_and(|reference| !reference.is_null())
    {
        return Err(Problem::conflict(
            "L’oggetto ha già una definizione del Compendium.",
        ));
    }
    let publication = publish_custom(tx, campaign, actor.account_id, character, item).await?;
    let mut definition = item.definition.clone();
    definition["reference"] = json!(publication.entry_reference());
    definition["customName"] = json!(true);
    definition["customDescription"] = json!(true);
    definition["publishedFromPossession"] = json!(true);
    definition["publicationReleaseId"] = json!(publication.release_id());
    sqlx::query(
        "UPDATE grimoria.inventory_items SET definition=$3,revision=revision+1 WHERE campaign_id=$1 AND id=$2",
    )
    .bind(campaign).bind(item.id).bind(definition).execute(&mut **tx).await?;
    Ok(json!(publication))
}

pub(super) async fn customize(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    item: &Item,
    name: Option<&str>,
    description: Option<&str>,
) -> Result<()> {
    if name.is_none() && description.is_none() {
        return Err(Problem::bad(
            "Indica cosa modificare nell’aspetto dell’oggetto.",
        ));
    }
    let mut definition = item.definition.clone();
    if let Some(name) = name {
        validate_text(name, 1, 160, "Controlla il nome dell’oggetto.")?;
        definition["name"] = json!(name.trim());
        definition["customName"] = json!(true);
    }
    if let Some(description) = description {
        validate_text(
            description,
            0,
            4000,
            "Controlla la descrizione dell’oggetto.",
        )?;
        definition["description"] = json!(description.trim());
        definition["customDescription"] = json!(true);
    }
    sqlx::query("UPDATE grimoria.inventory_items SET definition=$3,revision=revision+1 WHERE campaign_id=$1 AND id=$2")
        .bind(campaign).bind(item.id).bind(definition).execute(&mut **tx).await?;
    Ok(())
}

pub(super) async fn merge(tx: &mut Tx<'_>, campaign: Uuid, to: &Item, from: &Item) -> Result<i64> {
    let identical_grants = sqlx::query_scalar::<_, bool>(
        "SELECT NOT EXISTS (
             SELECT property_id,character_id,joined_at FROM grimoria.inventory_item_revelations WHERE campaign_id=$1 AND item_id=$2
             EXCEPT SELECT property_id,character_id,joined_at FROM grimoria.inventory_item_revelations WHERE campaign_id=$1 AND item_id=$3
         ) AND NOT EXISTS (
             SELECT property_id,character_id,joined_at FROM grimoria.inventory_item_revelations WHERE campaign_id=$1 AND item_id=$3
             EXCEPT SELECT property_id,character_id,joined_at FROM grimoria.inventory_item_revelations WHERE campaign_id=$1 AND item_id=$2
         )",
    )
    .bind(campaign).bind(to.id).bind(from.id).fetch_one(&mut **tx).await?;
    if to.id == from.id
        || to.definition != from.definition
        || to.secrets != from.secrets
        || !identical_grants
        || equipment::requires_instance(&to.definition, &to.runtime)
        || equipment::requires_instance(&from.definition, &from.runtime)
        || from.runtime["equipped"] == true
        || from.runtime["attuned"] == true
    {
        return Err(Problem::conflict(
            "Le due pile non hanno lo stesso stato e le stesse proprietà.",
        ));
    }
    let count = to
        .quantity
        .checked_add(from.quantity)
        .ok_or_else(Problem::internal)?;
    quantity(count)?;
    set_quantity(tx, campaign, to, count).await?;
    set_quantity(tx, campaign, from, 0).await?;
    Ok(count)
}

pub(super) async fn publish_custom(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: Uuid,
    character: Uuid,
    item: &Item,
) -> Result<Publication> {
    let mechanics = &item.definition["mechanics"];
    let definition = PossessionDefinition {
        name: item.public_name(),
        description: item.definition["description"].as_str().unwrap_or_default(),
        kind: mechanics["kind"].as_str().unwrap_or("item"),
        data: mechanics.get("data").cloned().unwrap_or_else(|| json!({})),
    };
    publish_possession(tx, campaign, actor, character, item.id, definition).await
}
