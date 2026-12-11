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

    fn blocks_new_spell(self, origin: Origin) -> bool {
        !matches!(origin, Origin::ArtifactOrDeitySpell)
            || matches!(self.artifact_or_deity_exemption, Scope::Spell)
    }

    pub(in crate::platform) fn suppresses_ongoing_spell(self, origin: Origin) -> bool {
        self.applies(origin, Intersection::Ongoing)
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform) struct CastContacts {
    pub(in crate::platform) origin: Origin,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    characters: BTreeMap<Uuid, BTreeSet<Uuid>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    creatures: BTreeMap<Uuid, BTreeSet<Uuid>>,
}

impl CastContacts {
    pub(in crate::platform) fn blocks_character(&self, character: Uuid) -> bool {
        self.characters.contains_key(&character)
    }

    pub(in crate::platform) fn blocks_creature(&self, creature: Uuid) -> bool {
        self.creatures.contains_key(&creature)
    }
}

pub(in crate::platform) async fn inventory_spell_origin(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    caster: Uuid,
    item: Option<Uuid>,
) -> Result<Origin> {
    let artifact = if let Some(item) = item {
        sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT FROM grimoria.inventory_items WHERE campaign_id=$1
             AND character_id=$2 AND id=$3 AND definition#>>'{mechanics,data,rarity}'='artifact')",
        )
        .bind(campaign)
        .bind(caster)
        .bind(item)
        .fetch_one(&mut **tx)
        .await?
    } else {
        false
    };
    Ok(if artifact {
        Origin::ArtifactOrDeitySpell
    } else {
        Origin::OrdinarySpell
    })
}

pub(in crate::platform) async fn capture_cast(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    caster: Uuid,
    cast: Uuid,
    item: Option<Uuid>,
) -> Result<()> {
    let captured: bool = sqlx::query_scalar(
        "SELECT suppression_contacts IS NOT NULL FROM grimoria.magic_casts WHERE id=$1",
    )
    .bind(cast)
    .fetch_one(&mut **tx)
    .await?;
    if captured {
        return Ok(());
    }
    let origin = inventory_spell_origin(tx, campaign, caster, item).await?;
    let presences: Vec<(bool, Uuid, DbJson<BTreeMap<Uuid, Profile>>)> = sqlx::query_as(
        "WITH recipients(creature,id,profiles) AS (
             SELECT false,s.character_id,s.state#>'{magicSuppression,character}'
             FROM grimoria.character_sheets s JOIN grimoria.characters c
                 ON (c.campaign_id,c.id)=(s.campaign_id,s.character_id)
             WHERE s.campaign_id=$1 AND c.status='active'
                 AND s.state#>'{magicSuppression,character}' IS NOT NULL
             UNION ALL
             SELECT true,(p->>'id')::uuid,p->'magicSuppressionPresence'
             FROM grimoria.combat_encounters e CROSS JOIN LATERAL jsonb_array_elements(e.state->'participants') p
             WHERE e.campaign_id=$1 AND e.ended_at IS NULL
                 AND e.session_id=(SELECT session_id FROM grimoria.magic_casts WHERE id=$2)
                 AND p ? 'magicSuppressionPresence'
         )
         SELECT r.creature,r.id,jsonb_object_agg(f.id::text,p.value)
         FROM recipients r CROSS JOIN LATERAL jsonb_each(r.profiles) p
         JOIN grimoria.active_suppression_sources f ON f.id=p.key::uuid
         WHERE f.campaign_id=$1
         GROUP BY r.creature,r.id",
    )
    .bind(campaign)
    .bind(cast)
    .fetch_all(&mut **tx)
    .await?;
    let mut characters = BTreeMap::new();
    let mut creatures = BTreeMap::new();
    for (creature, participant, DbJson(profiles)) in presences {
        let sources: BTreeSet<_> = profiles
            .into_iter()
            .filter_map(|(id, profile)| profile.blocks_new_spell(origin).then_some(id))
            .collect();
        if !sources.is_empty() {
            let contacts = if creature {
                &mut creatures
            } else {
                &mut characters
            };
            contacts.insert(participant, sources);
        }
    }
    sqlx::query("UPDATE grimoria.magic_casts SET suppression_contacts=$2 WHERE id=$1")
        .bind(cast)
        .bind(DbJson(CastContacts {
            origin,
            characters,
            creatures,
        }))
        .execute(&mut **tx)
        .await?;
    Ok(())
}

#[derive(sqlx::FromRow)]
pub(in crate::platform) struct Source {
    pub(in crate::platform) id: Uuid,
    pub(in crate::platform) caster: Option<Uuid>,
    pub(in crate::platform) participant: Option<Uuid>,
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
        "SELECT f.id,f.character_id AS caster,NULL::uuid AS participant,c.name AS caster_name,localized.summary->>'name' AS title,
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
         UNION ALL
         SELECT z.id,NULL,NULL,'Ambiente',z.name,e.entry#>'{data,magicSuppression}'
         FROM grimoria.environment_suppression_zones z
         JOIN grimoria.catalog_entries e ON (e.release_id,e.entry_id,e.revision)=
             (z.field_release_id,z.field_entry_id,z.field_revision)
         WHERE z.campaign_id=$1 AND z.ended_at IS NULL AND ($2::uuid IS NULL OR z.id=$2)
         UNION ALL
         SELECT z.id,NULL,z.participant_id,z.name,'Cono di antimagia',e.entry#>'{data,magicSuppression}'
         FROM grimoria.creature_antimagic_cones z
         JOIN grimoria.active_suppression_sources active ON (active.campaign_id,active.id)=(z.campaign_id,z.id)
         JOIN grimoria.catalog_entries e ON (e.release_id,e.entry_id,e.revision)=
             (z.field_release_id,z.field_entry_id,z.field_revision)
         WHERE z.campaign_id=$1 AND ($2::uuid IS NULL OR z.id=$2)
         ORDER BY title,id",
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
            let mut view = json!({"id":source.id,"casterId":source.caster,
                "casterName":source.caster_name,"title":source.title,
                "suppressesSummons":source.profile.suppresses_summons});
            if let Some(participant) = source.participant {
                view["participantId"] = json!(participant);
            }
            view
        })
        .collect())
}

pub(in crate::platform) async fn release_zone_from_sheets(
    tx: &mut Tx<'_>,
    actor: &GameActor,
    campaign: Uuid,
    session: Option<Uuid>,
    command: Uuid,
    id: Uuid,
) -> Result<()> {
    let affected =
        remove_concentration_dependents(tx, campaign, Uuid::nil(), id, true, false, true).await?;
    for (character, owner, incapacitated) in affected {
        if incapacitated && let Some(id) = concentration::current(tx, campaign, character).await? {
            concentration::finish(
                tx,
                actor,
                concentration::End {
                    campaign,
                    character,
                    id,
                    session,
                    command,
                    reason: "incapacitated",
                    bump_caster: false,
                },
            )
            .await?;
        }
        changed_for_character(tx, campaign, owner, "character.sheet_changed").await?;
    }
    Ok(())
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
    if effect.suppression_source
        || effect.antimagic_area_immune && matches!(intersection, Intersection::Area)
        || !source.profile.applies(origin, intersection)
    {
        return Err(Problem::conflict(
            "La fonte di soppressione lascia operativo questo effetto.",
        ));
    }
    Ok(update_links(&mut effect.suppressed_by, source.id, true))
}

pub(super) fn link_recorded_spell(effect: &mut Effect, id: Uuid, profile: Profile) -> bool {
    effect.operational
        && !effect.suppression_source
        && !effect.antimagic_area_immune
        && effect
            .cast_origin
            .is_some_and(|origin| profile.applies(origin, Intersection::Ongoing))
        && effect.suppressed_by.insert(id)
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

    pub(super) fn suppress_recorded_spell(&self, effect: &mut Effect) {
        for (&id, &profile) in &self.character {
            link_recorded_spell(effect, id, profile);
        }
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

pub(in crate::platform) fn suppresses_ongoing_spell(state: &Value, origin: Origin) -> Result<bool> {
    Ok(Presence::read(state)?
        .character
        .values()
        .any(|profile| profile.suppresses_ongoing_spell(origin)))
}

pub(in crate::platform::game) fn magical_item(definition: &Value) -> bool {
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
    let (mut state, owner): (Value, Uuid) = sqlx::query_as(
        "SELECT state,account_id FROM grimoria.character_sheets WHERE campaign_id=$1 AND character_id=$2 FOR UPDATE",
    ).bind(campaign).bind(character).fetch_one(&mut **tx).await?;
    let mut presence = Presence::read(&state)?;
    presence.character.insert(focus, profile);
    presence.store(&mut state);
    let mut effects = decode_effects(state.get("effects"))?;
    let changed = effects.iter_mut().fold(false, |prior, effect| {
        link_recorded_spell(effect, focus, profile) || prior
    });
    if changed {
        state["effects"] = json!(effects);
        super::super::transformation::reconcile_effects(&mut state, false)?;
    }
    let revision: i32 = sqlx::query_scalar(
        "UPDATE grimoria.character_sheets SET state=$3,revision=revision+1,updated_at=clock_timestamp()
         WHERE campaign_id=$1 AND character_id=$2 RETURNING revision",
    ).bind(campaign).bind(character).bind(DbJson(state)).fetch_one(&mut **tx).await?;
    changed_for_character(tx, campaign, owner, "character.sheet_changed").await?;
    changed_for_character(tx, campaign, owner, "inventory.changed").await?;
    crate::platform::events::changed_for_dms(tx, campaign, "combat.changed").await?;
    Ok(Some(revision))
}
