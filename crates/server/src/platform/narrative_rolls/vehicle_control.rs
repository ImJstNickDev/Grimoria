use super::{
    Deserialize, EntryRef, HeaderMap, Json, Path, PgPool, Problem, ProficiencyRank, Result,
    Serialize, State, Tx, Uuid, Value, begin, builder, game, json,
};

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Context {
    source: Source,
    terrain: Terrain,
    confirm_difficult: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Source {
    release_id: Uuid,
    entry_id: String,
    revision: i32,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Terrain {
    Land,
    Water,
}

impl Terrain {
    fn key(&self) -> &'static str {
        match self {
            Self::Land => "land",
            Self::Water => "water",
        }
    }
}

impl Context {
    pub(super) async fn proficiency(
        &self,
        tx: &mut Tx<'_>,
        campaign: Uuid,
        actor: &game::GameActor,
        kind: &str,
        session: Option<Uuid>,
        expected_session: Option<Uuid>,
    ) -> Result<EntryRef> {
        if !self.confirm_difficult || !matches!(kind, "ability" | "skill") {
            return Err(Problem::bad(
                "Conferma le circostanze difficili in una prova di caratteristica o abilità per controllare il veicolo.",
            ));
        }
        if expected_session != session {
            return Err(Problem::conflict("La sessione della prova è cambiata."));
        }
        super::options::require_module_tx(tx, campaign, "compendium").await?;
        let sql = format!(
            "{PROFILES} SELECT pack_id,version,proficiency_id,proficiency_revision FROM profiles"
        );
        let (pack_id, pack_version, entry_id, revision) =
            sqlx::query_as::<_, (String, String, String, i32)>(&sql)
                .bind(campaign)
                .bind(actor.account_id)
                .bind(self.source.release_id)
                .bind(&self.source.entry_id)
                .bind(self.source.revision)
                .bind(self.terrain.key())
                .fetch_optional(&mut **tx)
                .await?
                .ok_or_else(Problem::missing)?;
        Ok(EntryRef {
            pack_id,
            pack_version,
            entry_id,
            revision,
        })
    }
}

const PROFILES: &str = "WITH visible AS NOT MATERIALIZED (
    SELECT release_id,entry_id,pack_id,version,revision,kind,entry,source_name
    FROM grimoria.catalog_visible_entries($1,$2,true)
), profiles AS (
    SELECT source_entry.release_id,source_entry.entry_id,source_entry.revision,source_entry.source_name,
        terrain.key,prof.pack_id,prof.version,prof.entry_id AS proficiency_id,prof.revision AS proficiency_revision
    FROM visible source_entry
    CROSS JOIN (VALUES ('land'::text), ('water')) AS terrain(key)
    JOIN grimoria.catalog_relations link ON (link.release_id,link.entry_id)=(source_entry.release_id,source_entry.entry_id)
        AND link.kind=('/vehicleControl/' || terrain.key || '/target')
    JOIN visible prof ON (prof.release_id,prof.entry_id)=(link.target_release_id,link.target_entry_id)
    WHERE ($3::uuid IS NULL OR (source_entry.release_id,source_entry.entry_id,source_entry.revision)=($3,$4::text,$5::integer))
        AND ($6::text IS NULL OR terrain.key=$6)
        AND source_entry.kind='rule'
        AND source_entry.entry#>'{data,vehicleControl,version}'='1'::jsonb
        AND source_entry.entry->>'availability' IS DISTINCT FROM 'operational'
        AND prof.entry_id=source_entry.entry#>>ARRAY['data','vehicleControl',terrain.key,'target']
        AND prof.kind='proficiency' AND prof.entry#>>'{data,category}'='vehicle'
        AND prof.entry->>'availability' IS DISTINCT FROM 'operational'
)";

pub(super) async fn options(
    State(db): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<Value>> {
    let (mut tx, actor) = begin(&db, &headers, campaign).await?;
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    let mut sources = Vec::<Value>::new();
    if super::options::module_available_tx(&mut tx, campaign, "compendium").await? {
        let sql = format!(
            "{PROFILES}
             SELECT jsonb_build_object(
                 'source',jsonb_build_object('releaseId',p.release_id,'entryId',p.entry_id,'revision',p.revision),
                 'name',t.name,'manual',p.source_name,'terrains',jsonb_agg(DISTINCT p.key ORDER BY p.key))
             FROM profiles p
             JOIN LATERAL (
                 SELECT name FROM grimoria.catalog_translations
                 WHERE (release_id,entry_id)=(p.release_id,p.entry_id)
                 ORDER BY (language='it') DESC,(language='en') DESC,language LIMIT 1
             ) t ON true
             GROUP BY p.release_id,p.entry_id,p.revision,p.source_name,t.name
             ORDER BY lower(t.name),p.source_name,p.entry_id,p.release_id"
        );
        sources = sqlx::query_scalar(&sql)
            .bind(campaign)
            .bind(actor.account_id)
            .bind(None::<Uuid>)
            .bind(None::<String>)
            .bind(None::<i32>)
            .bind(None::<String>)
            .fetch_all(&mut *tx)
            .await?;
    }
    let session_id = game::live_session(&mut tx, campaign).await?;
    tx.commit().await?;
    Ok(Json(json!({"sources": sources, "sessionId": session_id})))
}

pub(super) fn rank(
    state: &Value,
    report: &Value,
    refs: &[builder::storage::SheetReference],
    proficiency: &EntryRef,
) -> ProficiencyRank {
    let trained = game::effective_training(state, report, refs)
        .into_iter()
        .any(|training| {
            (!training.sources.is_empty() || !training.expertise_sources.is_empty())
                && training.entry.is_some_and(|entry| {
                    entry.pack_id == proficiency.pack_id
                    && entry.entry_id == proficiency.entry_id
                    // Catalog revisions are immutable across releases of a pack.
                    && entry.revision == proficiency.revision
                    && refs.iter().any(|pin| {
                        pin.pack_id == entry.pack_id
                            && pin.pack_version == entry.pack_version
                            && pin.entry_id == entry.entry_id
                            && pin.revision == entry.revision
                            && pin.kind == "proficiency"
                            && pin.proficiency_category.as_deref() == Some("vehicle")
                    })
                })
        });
    if trained {
        ProficiencyRank::Proficient
    } else {
        ProficiencyRank::None
    }
}
