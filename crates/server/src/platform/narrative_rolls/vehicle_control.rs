use super::{
    Deserialize, EntryRef, Problem, ProficiencyRank, Result, Serialize, Tx, Uuid, Value, builder,
    game,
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
        let terrain = self.terrain.key();
        let (pack_id, pack_version, entry_id, revision) = sqlx::query_as::<_, (String, String, String, i32)>(
            "WITH visible AS NOT MATERIALIZED (
                SELECT release_id,entry_id,pack_id,version,revision,kind,entry
                  FROM grimoria.catalog_visible_entries($1,$2,true)
            )
            SELECT prof.pack_id,prof.version,prof.entry_id,prof.revision
              FROM visible source_entry
              JOIN grimoria.catalog_relations link ON (link.release_id,link.entry_id)=(source_entry.release_id,source_entry.entry_id)
                 AND link.kind=$6
              JOIN visible prof ON (prof.release_id,prof.entry_id)=(link.target_release_id,link.target_entry_id)
             WHERE source_entry.release_id=$3 AND source_entry.entry_id=$4 AND source_entry.revision=$5 AND source_entry.kind='rule'
               AND source_entry.entry#>'{data,vehicleControl,version}'='1'::jsonb
               AND source_entry.entry->>'availability' IS DISTINCT FROM 'operational'
               AND prof.entry_id=source_entry.entry#>>ARRAY['data','vehicleControl',$7::text,'target']
               AND prof.kind='proficiency' AND prof.entry#>>'{data,category}'='vehicle'
               AND prof.entry->>'availability' IS DISTINCT FROM 'operational'",
        )
        .bind(campaign)
        .bind(actor.account_id)
        .bind(self.source.release_id)
        .bind(&self.source.entry_id)
        .bind(self.source.revision)
        .bind(format!("/vehicleControl/{terrain}/target"))
        .bind(terrain)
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
