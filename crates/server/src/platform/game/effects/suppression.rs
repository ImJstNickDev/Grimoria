//! Positions and intersections are rulings made at the physical table. The
//! source lifetime comes from the exact cast and its active concentration.

use std::collections::{BTreeMap, BTreeSet};

use super::*;

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::platform) struct Profile {
    pub(in crate::platform) blocks_magic_action: bool,
    pub(in crate::platform) suppresses_summons: bool,
    artifact_or_deity_exemption: Scope,
    ongoing_effects: Scope,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Scope {
    Spell,
    SpellAndOtherMagic,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform) enum Origin {
    OrdinarySpell,
    ArtifactOrDeitySpell,
    OrdinaryMagic,
    ArtifactOrDeityMagic,
}

impl Origin {
    fn spell(self) -> bool {
        matches!(self, Self::OrdinarySpell | Self::ArtifactOrDeitySpell)
    }
}

#[derive(Clone, Copy, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform) enum Intersection {
    #[default]
    Ongoing,
    Area,
}

impl Profile {
    fn applies(self, origin: Origin, intersection: Intersection) -> bool {
        let classic_exemption =
            matches!(self.artifact_or_deity_exemption, Scope::SpellAndOtherMagic);
        if matches!(intersection, Intersection::Area) && !classic_exemption {
            return true;
        }
        let exempt = matches!(origin, Origin::ArtifactOrDeitySpell)
            || matches!(origin, Origin::ArtifactOrDeityMagic) && classic_exemption;
        !exempt
            && (origin.spell()
                || matches!(self.ongoing_effects, Scope::SpellAndOtherMagic)
                || matches!(intersection, Intersection::Area))
    }
}

#[derive(sqlx::FromRow)]
pub(in crate::platform) struct Source {
    pub(in crate::platform) id: Uuid,
    pub(in crate::platform) caster: Uuid,
    title: String,
    caster_name: String,
    pub(in crate::platform) profile: DbJson<Profile>,
}

async fn sources(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    instance: Option<Uuid>,
) -> Result<Vec<Source>> {
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    Ok(sqlx::query_as(
        "SELECT f.id,f.character_id AS caster,c.name AS caster_name,localized.summary->>'name' AS title,
                e.entry#>'{data,magicSuppression}' AS profile
         FROM grimoria.character_concentrations f
         JOIN grimoria.magic_casts v ON (v.campaign_id,v.character_id,v.spell_release_id)=
             (f.campaign_id,f.character_id,f.release_id)
             AND v.preview->>'concentrationAfter'=f.id::text
         JOIN grimoria.catalog_entry_details e ON (e.release_id,e.entry_id,e.revision)=
             (v.spell_release_id,f.entry_id,f.source_revision)
             AND e.pack_id=v.selection#>>'{spell,packId}'
             AND e.version=v.selection#>>'{spell,packVersion}'
             AND e.entry_id=v.selection#>>'{spell,entryId}'
             AND e.revision::text=v.selection#>>'{spell,revision}'
         JOIN grimoria.characters c ON (c.campaign_id,c.id)=(f.campaign_id,f.character_id)
         CROSS JOIN LATERAL grimoria.catalog_localized_entry(e.release_id,e.entry_id,'it') localized
         WHERE f.campaign_id=$1 AND f.ended_at IS NULL AND e.kind='spell'
            AND ($2::uuid IS NULL OR f.id=$2)
            AND v.status IN ('confirmed','resolved') AND e.entry#>'{data,magicSuppression}' IS NOT NULL
            AND c.status='active'
            AND grimoria.catalog_entry_visible($1,$3,true,e.release_id,e.entry_id,e.visibility)
         ORDER BY localized.summary->>'name',f.id",
    )
    .bind(campaign)
    .bind(instance)
    .bind(actor.account_id)
    .fetch_all(&mut **tx)
    .await?)
}

pub(in crate::platform) async fn source(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    id: Uuid,
) -> Result<Source> {
    sources(tx, campaign, actor, Some(id))
        .await?
        .pop()
        .ok_or_else(Problem::missing)
}

pub(in crate::platform) async fn source_views(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
) -> Result<Vec<Value>> {
    Ok(sources(tx, campaign, actor, None)
        .await?
        .into_iter()
        .map(|source| {
            json!({"id":source.id,"casterId":source.caster,"casterName":source.caster_name,"title":source.title,
            "suppressesSummons":source.profile.suppresses_summons})
        })
        .collect())
}

pub(in crate::platform) fn update_links(
    links: &mut BTreeSet<Uuid>,
    source: Uuid,
    enabled: bool,
) -> bool {
    if enabled {
        links.insert(source)
    } else {
        links.remove(&source)
    }
}

fn spell_reference(effect: &Effect) -> bool {
    effect
        .reference
        .as_ref()
        .is_some_and(|pin| pin.entry_id.starts_with("spell."))
}

#[derive(Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(super) enum Target {
    Character,
    Item {
        item_id: Uuid,
    },
    Effect {
        effect_id: Uuid,
        origin: Option<Origin>,
        #[serde(default)]
        intersection: Intersection,
    },
}

pub(super) fn set_effect(
    effect: &mut Effect,
    source: &Source,
    origin: Option<Origin>,
    intersection: Intersection,
    enabled: bool,
) -> Result<bool> {
    if !enabled {
        return Ok(update_links(&mut effect.suppressed_by, source.id, false));
    }
    let origin =
        origin.ok_or_else(|| Problem::bad("Attesta al tavolo l’origine dell’effetto magico."))?;
    if effect.exhaustion.is_some()
        || !effect.operational
        || origin.spell() != spell_reference(effect) && effect.reference.is_some()
    {
        return Err(Problem::bad(
            "L’origine dichiarata non corrisponde all’effetto operativo.",
        ));
    }
    if effect.suppression_source || !source.profile.applies(origin, intersection) {
        return Err(Problem::conflict(
            "La fonte di soppressione lascia operativo questo effetto.",
        ));
    }
    Ok(update_links(&mut effect.suppressed_by, source.id, true))
}

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Presence {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) character: BTreeMap<Uuid, Profile>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) items: BTreeMap<Uuid, BTreeSet<Uuid>>,
}

impl Presence {
    pub(super) fn read(state: &Value) -> Result<Self> {
        state.get("magicSuppression").map_or_else(
            || Ok(Self::default()),
            |raw| serde_json::from_value(raw.clone()).map_err(|_| Problem::internal()),
        )
    }

    pub(super) fn store(self, state: &mut Value) {
        if self.character.is_empty() && self.items.is_empty() {
            if let Some(state) = state.as_object_mut() {
                state.remove("magicSuppression");
            }
        } else {
            state["magicSuppression"] = json!(self);
        }
    }

    pub(super) fn remove(&mut self, source: Uuid) {
        self.character.remove(&source);
        self.items.retain(|_, links| {
            links.remove(&source);
            !links.is_empty()
        });
    }
}

pub(in crate::platform) async fn retain_owned_items(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    state: &mut Value,
) -> Result<()> {
    let mut presence = Presence::read(state)?;
    if presence.items.is_empty() {
        return Ok(());
    }
    let owned: BTreeSet<Uuid> = sqlx::query_scalar(
        "SELECT id FROM grimoria.inventory_items WHERE campaign_id=$1 AND character_id=$2
         AND id=ANY($3) AND quantity>0",
    )
    .bind(campaign)
    .bind(character)
    .bind(presence.items.keys().copied().collect::<Vec<_>>())
    .fetch_all(&mut **tx)
    .await?
    .into_iter()
    .collect();
    presence.items.retain(|id, _| owned.contains(id));
    presence.store(state);
    Ok(())
}

pub(in crate::platform) fn blocks_casting(state: &Value) -> Result<bool> {
    Ok(!Presence::read(state)?.character.is_empty())
}

pub(in crate::platform) fn blocks_magic_action(state: &Value) -> Result<bool> {
    Ok(Presence::read(state)?
        .character
        .values()
        .any(|source| source.blocks_magic_action))
}

pub(super) fn magical_item(definition: &Value) -> bool {
    definition
        .pointer("/mechanics/kind")
        .is_some_and(|kind| kind == "magic-item")
        || definition.pointer("/mechanics/data/magical") == Some(&Value::Bool(true))
}

pub(in crate::platform) fn item_suppressed(
    state: &Value,
    id: Uuid,
    definition: &Value,
) -> Result<bool> {
    let magical = magical_item(definition);
    let presence = Presence::read(state)?;
    Ok(magical && (presence.items.contains_key(&id) || !presence.character.is_empty()))
}

pub(in crate::platform) async fn activate_center(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    cast: Uuid,
    spell: &EntryRef,
    focus: Uuid,
) -> Result<Option<i32>> {
    let profile: Option<DbJson<Profile>> = sqlx::query_scalar(
        "SELECT e.entry#>'{data,magicSuppression}'
         FROM grimoria.magic_casts v JOIN grimoria.catalog_entry_details e ON v.spell_release_id=e.release_id
         JOIN grimoria.character_concentrations f ON (f.campaign_id,f.character_id,f.release_id,f.entry_id,f.source_revision)=
             (v.campaign_id,v.character_id,e.release_id,e.entry_id,e.revision)
         WHERE v.id=$1 AND (e.pack_id,e.version,e.entry_id,e.revision)=($2,$3,$4,$5)
         AND f.id=$6 AND f.ended_at IS NULL",
    )
    .bind(cast)
    .bind(&spell.pack_id)
    .bind(&spell.pack_version)
    .bind(&spell.entry_id)
    .bind(spell.revision)
    .bind(focus)
    .fetch_optional(&mut **tx)
    .await?
    .flatten();
    let Some(DbJson(profile)) = profile else {
        return Ok(None);
    };
    let (revision, owner): (i32, Uuid) = sqlx::query_as(
        "UPDATE grimoria.character_sheets SET state=jsonb_set(state,'{magicSuppression}',
            jsonb_set(COALESCE(state->'magicSuppression','{}'),'{character}',
                COALESCE(state#>'{magicSuppression,character}','{}') || jsonb_build_object($3::text,$4::jsonb))),
            revision=revision+1,updated_at=clock_timestamp()
         WHERE campaign_id=$1 AND character_id=$2 RETURNING revision,account_id",
    )
    .bind(campaign).bind(character).bind(focus).bind(DbJson(profile)).fetch_one(&mut **tx).await?;
    changed_for_character(tx, campaign, owner, "character.sheet_changed").await?;
    changed_for_character(tx, campaign, owner, "inventory.changed").await?;
    crate::platform::events::changed_for_dms(tx, campaign, "combat.changed").await?;
    Ok(Some(revision))
}
