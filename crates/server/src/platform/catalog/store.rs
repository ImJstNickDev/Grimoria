//! Prepare a release against the visible catalog, then write it in the caller's transaction.
use std::collections::{BTreeMap, BTreeSet, VecDeque};

use grimoria_compendium::{
    Pack, ValidationError,
    archive::{DecodedArchive, verify_assets, verify_illustrations},
    validate_relations, validate_ritual_grants,
};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::platform::{Problem, Result};
type Tx<'a> = Transaction<'a, Postgres>;
pub(super) type Assets = BTreeMap<String, Vec<u8>>;

pub(super) fn diagnostic(path: &str, code: &str, message: impl Into<String>) -> ValidationError {
    ValidationError {
        path: path.into(),
        code: code.into(),
        message: message.into(),
    }
}

#[derive(Clone, sqlx::FromRow)]
struct Target {
    ritual: bool,
    grapple_action: bool,
    grapple_condition: bool,
    entry_id: String,
    kind: String,
    revision: i32,
    release_id: Uuid,
    pack_id: String,
    scope: String,
}

#[derive(Serialize)]
struct Edge<'a> {
    entry_id: &'a str,
    kind: String,
    target_release_id: Uuid,
    target_entry_id: String,
}

struct Candidate<'a> {
    pack: &'a Pack,
    assets: &'a Assets,
    id: Uuid,
    existing: bool,
    campaign_id: Option<Uuid>,
    digest: String,
    dependencies: Vec<Uuid>,
    entries: Vec<Value>,
    edges: Vec<Edge<'a>>,
}

pub(super) enum Assessment<'a> {
    Valid(Prepared<'a>),
    Invalid(Vec<ValidationError>),
}

pub(super) struct Prepared<'a>(Candidate<'a>);

impl Prepared<'_> {
    pub(super) fn existing(&self) -> bool {
        self.0.existing
    }

    pub(super) async fn write(self, tx: &mut Tx<'_>) -> Result<Uuid> {
        let c = self.0;
        if c.existing {
            return Ok(c.id);
        }
        let m = &c.pack.manifest;
        let pack_key: Uuid = sqlx::query_scalar(
            "WITH inserted AS (
               INSERT INTO grimoria.catalog_packs(id,pack_id,campaign_id) VALUES ($1,$2,$3)
               ON CONFLICT(scope,pack_id) DO NOTHING RETURNING id)
             SELECT id FROM inserted UNION ALL
             SELECT id FROM grimoria.catalog_packs WHERE pack_id=$2 AND campaign_id IS NOT DISTINCT FROM $3",
        ).bind(Uuid::new_v4()).bind(&m.id).bind(c.campaign_id).fetch_one(&mut **tx).await?;

        sqlx::query("INSERT INTO grimoria.catalog_releases(id,pack_key,pack_id,version,name,campaign_id,manifest,digest)
                     VALUES ($1,$2,$3,$4,$5,$6,$7,$8)")
            .bind(c.id).bind(pack_key).bind(&m.id).bind(&m.version).bind(&m.name)
            .bind(c.campaign_id).bind(json!(m)).bind(c.digest).execute(&mut **tx).await?;
        sqlx::query(
            "INSERT INTO grimoria.catalog_sources(release_id,source_id,name,edition,family)
                     SELECT $1,id,name,edition,family FROM jsonb_to_recordset($2)
                     AS s(id text,name text,edition text,family text)",
        )
        .bind(c.id)
        .bind(json!(m.sources))
        .execute(&mut **tx)
        .await?;
        let entries = Value::Array(c.entries);
        sqlx::query(
            "INSERT INTO grimoria.catalog_revisions(pack_key,entry_id,revision,fingerprint)
                     SELECT $1,entry->>'id',(entry->>'revision')::int,fingerprint
                     FROM jsonb_to_recordset($2) AS e(entry jsonb,fingerprint text)
                     ON CONFLICT (pack_key,entry_id,revision) DO NOTHING",
        )
        .bind(pack_key)
        .bind(&entries)
        .execute(&mut **tx)
        .await?;
        sqlx::query("INSERT INTO grimoria.catalog_entries(release_id,pack_key,entry_id,source_id,kind,revision,fingerprint,visibility,entry,operational)
                     SELECT $1,$2,entry->>'id',entry->>'source',entry->>'kind',(entry->>'revision')::int,
                            fingerprint,entry->>'visibility',entry,grimoria.catalog_entry_operational(entry)
                     FROM jsonb_to_recordset($3) AS e(entry jsonb,fingerprint text)")
            .bind(c.id).bind(pack_key).bind(entries).execute(&mut **tx).await?;
        sqlx::query("INSERT INTO grimoria.catalog_translations(release_id,entry_id,language,name,description,aliases)
                     SELECT release_id,entry_id,t.key,t.value->>'name',t.value->>'description',
                            ARRAY(SELECT jsonb_array_elements_text(t.value->'aliases'))
                     FROM grimoria.catalog_entries CROSS JOIN LATERAL jsonb_each(entry->'translations') t
                     WHERE release_id=$1")
            .bind(c.id).execute(&mut **tx).await?;
        sqlx::query(
            "INSERT INTO grimoria.catalog_dependencies(release_id,dependency_release_id)
                     SELECT $1,unnest($2::uuid[])",
        )
        .bind(c.id)
        .bind(&c.dependencies)
        .execute(&mut **tx)
        .await?;
        sqlx::query("INSERT INTO grimoria.catalog_relations(release_id,entry_id,kind,target_release_id,target_entry_id)
                     SELECT $1,entry_id,kind,target_release_id,target_entry_id FROM jsonb_to_recordset($2)
                     AS r(entry_id text,kind text,target_release_id uuid,target_entry_id text)")
            .bind(c.id).bind(json!(c.edges)).execute(&mut **tx).await?;
        for asset in &m.assets {
            sqlx::query("INSERT INTO grimoria.catalog_assets(release_id,path,sha256,content) VALUES ($1,$2,$3,$4)")
                .bind(c.id).bind(&asset.path).bind(&asset.sha256).bind(&c.assets[&asset.path])
                .execute(&mut **tx).await?;
        }
        Ok(c.id)
    }
}

pub(super) async fn preview(
    tx: &mut Tx<'_>,
    pack: Pack,
    assets: Assets,
    campaign_id: Option<Uuid>,
) -> Result<Vec<ValidationError>> {
    let candidate = match validate_publication(pack, assets).await? {
        Ok(candidate) => candidate,
        Err(error) => return Ok(vec![error]),
    };
    Ok(
        match assess_verified(tx, &candidate.pack, &candidate.assets, campaign_id, false).await? {
            Assessment::Valid(_) => vec![],
            Assessment::Invalid(errors) => errors,
        },
    )
}

pub(super) async fn install(
    tx: &mut Tx<'_>,
    pack: Pack,
    assets: Assets,
    campaign_id: Option<Uuid>,
) -> Result<(Uuid, bool)> {
    let candidate = validate_publication(pack, assets)
        .await?
        .map_err(|error| Problem::bad(&format!("{} · {}", error.path, error.message)))?;
    match assess_verified(tx, &candidate.pack, &candidate.assets, campaign_id, true).await? {
        Assessment::Valid(candidate) => {
            let created = !candidate.existing();
            Ok((candidate.write(tx).await?, created))
        }
        Assessment::Invalid(errors) => {
            let error = &errors[0];
            let message = format!("{} · {}", error.path, error.message);
            Err(if conflict(&errors) {
                Problem::conflict(&message)
            } else {
                Problem::bad(&message)
            })
        }
    }
}

pub(super) fn conflict(errors: &[ValidationError]) -> bool {
    errors.iter().any(|e| {
        matches!(
            e.code.as_str(),
            "release_conflict" | "revision_conflict" | "source_conflict" | "identity_conflict"
        )
    })
}

fn digest(value: &Value) -> Result<String> {
    let bytes = serde_json::to_vec(value).map_err(|_| Problem::internal())?;
    Ok(format!("{:x}", Sha256::digest(bytes)))
}

pub(super) fn verify_pack_assets(
    pack: &Pack,
    assets: &Assets,
) -> std::result::Result<(), ValidationError> {
    verify_assets(&pack.manifest, assets)?;
    verify_illustrations(pack, assets)
}

// A homebrew variant can inherit several fully decoded illustrations from an
// installed release. Keep image parsing off the async executor and retain the
// checked bytes without cloning them.
async fn validate_publication(
    pack: Pack,
    assets: Assets,
) -> Result<std::result::Result<DecodedArchive, ValidationError>> {
    tokio::task::spawn_blocking(move || {
        verify_pack_assets(&pack, &assets)?;
        Ok(DecodedArchive { pack, assets })
    })
    .await
    .map_err(|_| Problem::internal())
}

// The upload decoder has already verified every asset in its blocking task,
// before acquiring a database connection. Preserve those exact bytes through commit.
pub(super) async fn assess_upload<'a>(
    tx: &mut Tx<'_>,
    upload: &'a DecodedArchive,
    writing: bool,
) -> Result<Assessment<'a>> {
    assess_verified(tx, &upload.pack, &upload.assets, None, writing).await
}

pub(super) async fn lock_writes(tx: &mut Tx<'_>) -> Result<()> {
    // Shared across owner installs and campaign publications, including multiple
    // server processes. An identity and its bindings cannot change between preflight
    // and insertion.
    sqlx::query("SELECT pg_advisory_xact_lock(1380275027, 3)")
        .execute(&mut **tx)
        .await?;
    Ok(())
}

async fn assess_verified<'a>(
    tx: &mut Tx<'_>,
    pack: &'a Pack,
    assets: &'a Assets,
    campaign_id: Option<Uuid>,
    writing: bool,
) -> Result<Assessment<'a>> {
    if writing {
        lock_writes(tx).await?;
    }
    let m = &pack.manifest;
    let content_digest = digest(&json!(pack))?;
    let old: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT id,digest FROM grimoria.catalog_releases WHERE pack_id=$1 AND version=$2
         AND campaign_id IS NOT DISTINCT FROM $3",
    )
    .bind(&m.id)
    .bind(&m.version)
    .bind(campaign_id)
    .fetch_optional(&mut **tx)
    .await?;
    let mut candidate = Candidate {
        pack,
        assets,
        id: Uuid::new_v4(),
        existing: false,
        campaign_id,
        digest: content_digest,
        dependencies: vec![],
        entries: vec![],
        edges: vec![],
    };
    if let Some((id, digest)) = old {
        if digest != candidate.digest {
            return Ok(Assessment::Invalid(vec![diagnostic(
                "/manifest/version",
                "release_conflict",
                "Questa versione è già installata con un contenuto diverso.",
            )]));
        }
        candidate.id = id;
        candidate.existing = true;
        return Ok(Assessment::Valid(Prepared(candidate)));
    }
    let mut errors = vec![];
    for (i, d) in m.dependencies.iter().enumerate() {
        let path = format!("/manifest/dependencies/{i}");
        if d.id == m.id {
            errors.push(diagnostic(
                &path,
                "dependency_cycle",
                format!(
                    "Ciclo delle dipendenze: {}@{} → {}@{}.",
                    m.id, m.version, d.id, d.version
                ),
            ));
            continue;
        }
        let available: Vec<Uuid> = sqlx::query_scalar(
            "SELECT id FROM grimoria.catalog_releases WHERE pack_id=$1 AND version=$2
             AND (campaign_id IS NULL OR campaign_id=$3)",
        )
        .bind(&d.id)
        .bind(&d.version)
        .bind(campaign_id)
        .fetch_all(&mut **tx)
        .await?;
        match available.as_slice() {
            [id] => candidate.dependencies.push(*id),
            [] => errors.push(diagnostic(
                &path,
                "missing_dependency",
                format!("Dipendenza non disponibile: {}@{}.", d.id, d.version),
            )),
            _ => errors.push(diagnostic(
                &path,
                "ambiguous_dependency",
                "Più release visibili corrispondono alla dipendenza.",
            )),
        }
    }
    if !errors.is_empty() {
        return Ok(Assessment::Invalid(errors));
    }
    if let Some(error) = check_graph(tx, pack, &candidate.dependencies).await? {
        return Ok(Assessment::Invalid(vec![error]));
    }
    let external: Vec<Target> = sqlx::query_as(
        "SELECT entry_id,kind,revision,release_id,r.pack_id,r.scope,
                COALESCE(e.entry #> '{data,ritual}'='true'::jsonb,false) AS ritual,
                COALESCE(e.kind='action' AND e.entry #>> '{data,economy}'='action'
                         AND NOT (e.entry->'data' ? 'grappleEscape'),false) AS grapple_action,
                COALESCE(e.kind='condition' AND
                         ((e.entry #>> '{data,effectLifecycle,condition,kind}'='grappled'
                           AND e.entry #>> '{data,effectLifecycle,condition,edition}'='2014')
                          OR (r.pack_id='official.phb-2014' AND e.entry_id='condition.phb-2014.condition-grappled'
                              AND e.entry #> '{data,effectLifecycle,condition}' IS NULL)),false) AS grapple_condition
         FROM grimoria.catalog_entries e
         JOIN grimoria.catalog_releases r ON r.id=e.release_id WHERE release_id=ANY($1)",
    )
    .bind(&candidate.dependencies)
    .fetch_all(&mut **tx)
    .await?;
    let mut targets = BTreeMap::new();
    for target in external {
        if targets.insert(target.entry_id.clone(), target).is_some() {
            errors.push(diagnostic(
                "/manifest/dependencies",
                "ambiguous_entry",
                "Le dipendenze espongono la stessa identità.",
            ));
        }
    }
    let external_kinds = targets
        .iter()
        .map(|(id, t)| (id.clone(), t.kind.clone()))
        .collect();
    errors.extend(validate_relations(pack, &external_kinds));
    let rituals = targets
        .values()
        .filter(|target| target.kind == "spell" && target.ritual)
        .map(|target| target.entry_id.as_str())
        .collect();
    errors.extend(validate_ritual_grants(pack, &rituals));
    let scope = campaign_id.map_or_else(|| "instance".into(), |id| id.to_string());
    for (i, e) in pack.entries.iter().enumerate() {
        let local = Target {
            ritual: e.data["ritual"] == true,
            grapple_action: e.kind == "action"
                && e.data["economy"] == "action"
                && e.data.get("grappleEscape").is_none(),
            grapple_condition: e.kind == "condition"
                && ((e
                    .data
                    .pointer("/effectLifecycle/condition/kind")
                    .and_then(Value::as_str)
                    == Some("grappled")
                    && e.data
                        .pointer("/effectLifecycle/condition/edition")
                        .and_then(Value::as_str)
                        == Some("2014"))
                    || (m.id == "official.phb-2014"
                        && e.id == "condition.phb-2014.condition-grappled"
                        && e.data.pointer("/effectLifecycle/condition").is_none())),
            entry_id: e.id.clone(),
            kind: e.kind.clone(),
            revision: e.revision,
            release_id: candidate.id,
            pack_id: m.id.clone(),
            scope: scope.clone(),
        };
        if targets.insert(e.id.clone(), local).is_some() {
            errors.push(diagnostic(
                &format!("/entries/{i}/id"),
                "identity_conflict",
                "L’identità esiste anche nelle dipendenze.",
            ));
        }
    }
    if !errors.is_empty() {
        return Ok(Assessment::Invalid(errors));
    }
    for (index, entry) in pack.entries.iter().enumerate() {
        let Some(profile) = entry.data.get("grappleEscape") else {
            continue;
        };
        let grapple = profile["grappleAction"]["target"]
            .as_str()
            .and_then(|id| targets.get(id));
        let condition = profile["condition"]["target"]
            .as_str()
            .and_then(|id| targets.get(id));
        for (role, valid) in [
            (
                "grappleAction",
                grapple.is_some_and(|target| target.grapple_action && target.entry_id != entry.id),
            ),
            (
                "condition",
                condition.is_some_and(|target| target.grapple_condition),
            ),
        ] {
            if !valid {
                errors.push(diagnostic(
                    &format!("/entries/{index}/data/grappleEscape/{role}/target"),
                    "invalid_grapple_escape_reference",
                    "La fuga richiede l’azione iniziale e la condizione Afferrato nelle release esatte del pack.",
                ));
            }
        }
    }
    if !errors.is_empty() {
        return Ok(Assessment::Invalid(errors));
    }
    let asset_hashes: BTreeMap<_, _> = m
        .assets
        .iter()
        .map(|asset| (asset.path.as_str(), asset.sha256.as_str()))
        .collect();
    for e in &pack.entries {
        let mut bindings = BTreeMap::new();
        let relations = e
            .relations
            .iter()
            .map(|r| (r.kind.clone(), r.target.clone()));
        let embedded = grimoria_compendium::domain_schema::references(&e.data);
        let edges: BTreeSet<_> = relations.chain(embedded).collect();
        for (kind, id) in edges {
            let target = targets.get(&id).ok_or_else(Problem::internal)?;
            bindings.insert(
                id.clone(),
                json!([target.scope, target.pack_id, target.revision]),
            );
            candidate.edges.push(Edge {
                entry_id: &e.id,
                kind,
                target_release_id: target.release_id,
                target_entry_id: id,
            });
        }
        let entry = json!(e);
        // A token image is part of the revision even if a later archive reuses its path.
        let token_digest = e
            .data
            .pointer("/vtt/tokenAsset")
            .and_then(Value::as_str)
            .and_then(|path| asset_hashes.get(path));
        let mut revision = vec![entry.clone(), json!(bindings), json!(token_digest)];
        // Preserve the fingerprint of installed revisions which predate illustrations.
        if !e.illustrations.is_empty() {
            let illustration_digests = e
                .illustrations
                .iter()
                .map(|illustration| {
                    asset_hashes
                        .get(illustration.path.as_str())
                        .copied()
                        .ok_or_else(Problem::internal)
                })
                .collect::<Result<Vec<_>>>()?;
            revision.push(json!(illustration_digests));
        }
        if let Some(path) = &e.thumbnail {
            let thumbnail_digest = asset_hashes
                .get(path.as_str())
                .ok_or_else(Problem::internal)?;
            revision.push(json!({"thumbnail": thumbnail_digest}));
        }
        if let Some(origin) = &e.thumbnail_source {
            let target = targets.get(origin).ok_or_else(Problem::internal)?;
            revision.push(json!({"thumbnailSourceRevision": target.revision}));
        }
        let fingerprint = digest(&Value::Array(revision))?;
        candidate
            .entries
            .push(json!({"entry":entry,"fingerprint":fingerprint}));
    }
    check_identities(tx, &candidate, &mut errors).await?;
    Ok(if errors.is_empty() {
        Assessment::Valid(Prepared(candidate))
    } else {
        Assessment::Invalid(errors)
    })
}

async fn check_identities(
    tx: &mut Tx<'_>,
    c: &Candidate<'_>,
    errors: &mut Vec<ValidationError>,
) -> Result<()> {
    let m = &c.pack.manifest;
    let conflicts: Vec<(i64,)> = sqlx::query_as(
        "SELECT DISTINCT s.ord FROM jsonb_array_elements($1) WITH ORDINALITY AS s(data,ord)
         JOIN grimoria.catalog_sources old ON old.source_id=s.data->>'id'
         JOIN grimoria.catalog_releases r ON r.id=old.release_id
         WHERE (r.campaign_id IS NULL OR r.campaign_id=$2)
         AND (old.edition <> s.data->>'edition' OR old.family <> s.data->>'family') ORDER BY s.ord",
    )
    .bind(json!(m.sources))
    .bind(c.campaign_id)
    .fetch_all(&mut **tx)
    .await?;
    for (i,) in conflicts {
        errors.push(diagnostic(
            &format!("/manifest/sources/{}/id", i - 1),
            "source_conflict",
            "L’edizione o la famiglia della fonte differisce da quella installata.",
        ));
    }
    let conflicts: Vec<(i64, String)> = sqlx::query_as(
        "WITH submitted AS (SELECT value->'entry' AS e,value->>'fingerprint' AS fingerprint, ord
            FROM jsonb_array_elements($1) WITH ORDINALITY AS j(value,ord))
         SELECT DISTINCT s.ord,
            CASE WHEN r.pack_id<>$2 OR r.campaign_id IS DISTINCT FROM $3 THEN 'identity_conflict'
                 ELSE 'revision_conflict' END
         FROM submitted s JOIN grimoria.catalog_entries old ON old.entry_id=s.e->>'id'
         JOIN grimoria.catalog_releases r ON r.id=old.release_id
         WHERE (r.campaign_id IS NULL OR r.campaign_id=$3) AND
         (r.pack_id<>$2 OR r.campaign_id IS DISTINCT FROM $3 OR
          (old.revision=(s.e->>'revision')::int AND old.fingerprint<>s.fingerprint))
         ORDER BY 1,2",
    )
    .bind(json!(c.entries))
    .bind(&m.id)
    .bind(c.campaign_id)
    .fetch_all(&mut **tx)
    .await?;
    for (i, code) in conflicts {
        let (field, message) = if code == "revision_conflict" {
            (
                "revision",
                "I dati o i riferimenti di questa revisione sono già fissati. Assegna una nuova revisione.",
            )
        } else {
            (
                "id",
                "L’identità appartiene già a un altro pacchetto visibile.",
            )
        };
        errors.push(diagnostic(
            &format!("/entries/{}/{field}", i - 1),
            &code,
            message,
        ));
    }
    Ok(())
}

#[derive(sqlx::FromRow)]
struct GraphNode {
    id: Uuid,
    pack_id: String,
    version: String,
    children: Vec<Uuid>,
}

async fn check_graph(
    tx: &mut Tx<'_>,
    pack: &Pack,
    direct: &[Uuid],
) -> Result<Option<ValidationError>> {
    if direct.is_empty() {
        return Ok(None);
    }
    // UNION by release ID bounds a diamond-shaped graph by reachable releases.
    let rows: Vec<GraphNode> = sqlx::query_as(
        "WITH RECURSIVE closure(id) AS (
           SELECT unnest($1::uuid[]) UNION SELECT d.dependency_release_id FROM closure c
           JOIN grimoria.catalog_dependencies d ON d.release_id=c.id)
         SELECT r.id,r.pack_id,r.version,ARRAY(SELECT d.dependency_release_id FROM
           grimoria.catalog_dependencies d WHERE d.release_id=r.id ORDER BY d.dependency_release_id) AS children
         FROM closure JOIN grimoria.catalog_releases r USING(id)",
    ).bind(direct).fetch_all(&mut **tx).await?;
    let graph: BTreeMap<_, _> = rows.into_iter().map(|n| (n.id, n)).collect();
    let mut queue: VecDeque<_> = direct.iter().map(|&id| (id, None)).collect();
    let mut parents = BTreeMap::new();
    let mut packs = BTreeSet::new();
    while let Some((id, parent)) = queue.pop_front() {
        if parents.contains_key(&id) {
            continue;
        }
        parents.insert(id, parent);
        let node = graph.get(&id).ok_or_else(Problem::internal)?;
        if node.pack_id == pack.manifest.id {
            let mut path = vec![];
            let mut current = Some(id);
            while let Some(key) = current {
                let n = &graph[&key];
                path.push(format!("{}@{}", n.pack_id, n.version));
                current = parents[&key];
            }
            path.push(format!("{}@{}", pack.manifest.id, pack.manifest.version));
            path.reverse();
            return Ok(Some(diagnostic(
                "/manifest/dependencies",
                "dependency_cycle",
                format!("Ciclo delle dipendenze: {}.", path.join(" → ")),
            )));
        }
        if !packs.insert(&node.pack_id) {
            return Ok(Some(diagnostic(
                "/manifest/dependencies",
                "incompatible_dependency",
                format!(
                    "Le dipendenze richiedono release incompatibili di {}.",
                    node.pack_id
                ),
            )));
        }
        queue.extend(node.children.iter().map(|&child| (child, Some(id))));
    }
    Ok(None)
}
