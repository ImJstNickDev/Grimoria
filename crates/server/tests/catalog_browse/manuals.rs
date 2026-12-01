use crate::{account, get, install, pack, request, source};

use axum::{
    Router,
    http::{Method, StatusCode},
};
use serde_json::{Value, json};
use sqlx::{ConnectOptions, PgPool};
use uuid::Uuid;

const ATLAS: &str =
    include_str!("../../../../contracts/compendium/domains/lantern-atlas.fixture.json");
const ATLAS_PACK: &str = "synthetic.lantern";
const CLASS: &str = "class.lantern.keeper";
const CREATURE: &str = "creature.lantern.moth";
const ITEM: &str = "magic-item.lantern.reel";
const SPELL: &str = "spell.lantern.fan";
const LINEAGE: &str = "lineage.lantern.reed";

struct Table {
    app: Router,
    campaign: Uuid,
    owner: String,
    player: String,
    player_id: Uuid,
}

impl Table {
    async fn new(db: &PgPool) -> Self {
        let url = db.connect_options().to_url_lossy();
        grimoria_storage::migrate(url.as_str()).await.unwrap();
        let app = grimoria_server::platform::router(db.clone());
        let (dm, owner) = account(db, "owner").await;
        let (player_id, player) = account(db, "member").await;
        let campaign = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO grimoria.campaigns(id,name,owner_id) VALUES($1,'Lantern table',$2)",
        )
        .bind(campaign)
        .bind(dm)
        .execute(db)
        .await
        .unwrap();
        sqlx::query("INSERT INTO grimoria.memberships(campaign_id,account_id,role) VALUES($1,$2,'dm'),($1,$3,'player')")
            .bind(campaign)
            .bind(dm)
            .bind(player_id)
            .execute(db)
            .await
            .unwrap();
        Self {
            app,
            campaign,
            owner,
            player,
            player_id,
        }
    }

    fn catalog(&self, path: &str) -> String {
        format!("/api/v1/campaigns/{}/catalog/{path}", self.campaign)
    }

    async fn activate(&self, releases: &[Uuid]) {
        let (status, response) = request(
            &self.app,
            &self.owner,
            Method::PUT,
            &self.catalog("lock"),
            json!({"ruleset":"2024", "releaseIds":releases}),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{response}");
    }

    async fn entry(&self, id: &str) -> Value {
        get(
            &self.app,
            &self.player,
            &self.catalog(&format!("entries/{id}")),
        )
        .await
    }

    async fn search(&self, query: &str) -> Value {
        get(
            &self.app,
            &self.player,
            &self.catalog(&format!("search?{query}")),
        )
        .await
    }

    async fn install(&self, pack: Value) -> Uuid {
        install(&self.app, &self.owner, pack).await
    }
}

fn atlas() -> Value {
    let mut pack: Value = serde_json::from_str(ATLAS).unwrap();
    pack["manifest"]["sources"][0]["edition"] = json!("2024");
    card(&mut pack, CREATURE)["visibility"] = json!("public");
    pack
}

fn card<'a>(pack: &'a mut Value, id: &str) -> &'a mut Value {
    pack["entries"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|entry| entry["id"] == id)
        .unwrap()
}

fn granted(id: &str) -> Value {
    json!({"kind":"entry","entry":{"target":id}})
}

// #69, #70, #71, #75: trace catalog selections and references through the
// active release. Keep a previous artifact revision reachable after an update.
#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn lantern_atlas_covers_character_path_rules_creature_actions_and_item_tables(db: PgPool) {
    let table = Table::new(&db).await;
    let mut atlas = atlas();
    let background = "background.lantern.lamplighter";
    let gear = "equipment.lantern.stand";
    let species = "species.lantern.vellum";
    let rule_id = "rule.lantern.wet-ink";
    let roll_table = "table.lantern.visitors";

    card(&mut atlas, CLASS)["data"]["levels"][1]["grants"] = json!([granted(SPELL)]);
    card(&mut atlas, background)["data"]["grants"] = json!([granted(gear)]);
    card(&mut atlas, SPELL)["relations"] = json!([{"kind":"addToSpellList","target":CLASS}]);
    let artifact = &mut card(&mut atlas, ITEM)["data"];
    artifact["rarity"] = json!("artifact");
    artifact.as_object_mut().unwrap().remove("base");
    card(&mut atlas, roll_table)["visibility"] = json!("public");
    card(&mut atlas, rule_id)["relations"] = json!([
        {"kind":"references","target":ITEM},
        {"kind":"references","target":CREATURE}
    ]);
    card(&mut atlas, roll_table)["data"]["rows"][1]["references"] = json!([{"target":ITEM}]);

    let first = table.install(atlas.clone()).await;
    table.activate(&[first]).await;

    let class = table.entry(CLASS).await;
    assert_eq!(class["data"]["levels"][0]["level"], 1);
    assert_eq!(
        class["data"]["levels"][0]["features"][0]["target"],
        "feature.lantern.fold"
    );
    assert_eq!(table.entry("feature.lantern.fold").await["kind"], "feature");
    assert_eq!(class["data"]["levels"][1]["level"], 2);
    assert_eq!(
        class["data"]["levels"][1]["grants"][0]["entry"]["target"],
        SPELL
    );
    assert_eq!(
        table.entry(species).await["data"]["traits"][0]["target"],
        "trait.lantern.corner"
    );
    assert_eq!(table.entry("trait.lantern.corner").await["kind"], "trait");
    assert_eq!(
        table.entry(background).await["data"]["grants"][0]["entry"]["target"],
        gear
    );
    assert_eq!(table.entry(gear).await["kind"], "equipment");
    let spell = table.entry(SPELL).await;
    assert_eq!(spell["relations"][0]["target"], CLASS);
    assert_eq!(spell["relations"][0]["releaseId"], json!(first));

    let roll = table.entry(roll_table).await;
    assert_eq!(roll["data"]["rows"][0]["cells"][0], "Dawn");
    assert_eq!(roll["data"]["rows"][1]["references"][0]["target"], ITEM);
    let item = table.entry(ITEM).await;
    assert_eq!(item["data"]["rarity"], "artifact");
    assert_eq!(item["data"]["charges"]["maximum"], 3);

    let rule = table.entry(rule_id).await;
    let links = rule["relations"].as_array().unwrap();
    assert!(
        links.iter().any(|link| link["target"] == ITEM
            && link["releaseId"] == json!(first)
            && link["revision"] == 2),
        "{rule}"
    );
    assert!(
        links
            .iter()
            .any(|link| link["target"] == CREATURE && link["releaseId"] == json!(first)),
        "{rule}"
    );
    let hits = table.search("q=Inset+Moth&kind=creature").await;
    assert_eq!(hits["total"], 1);
    assert_eq!(hits["items"][0]["id"], CREATURE);
    let creature = table.entry(CREATURE).await;
    assert_eq!(creature["releaseId"], json!(first));
    assert_eq!(creature["revision"], 3);
    assert_eq!(
        creature["data"]["statBlock"]["actions"][0]["entry"]["target"],
        "action.lantern.flick"
    );
    assert_eq!(
        table.entry("action.lantern.flick").await["data"]["economy"],
        "action"
    );

    sqlx::query("INSERT INTO grimoria.catalog_references(id,campaign_id,account_id,consumer,release_id,entry_id,revision)
        VALUES($1,$2,$3,'Lantern character',$4,$5,2)")
        .bind(Uuid::new_v4()).bind(table.campaign).bind(table.player_id).bind(first).bind(ITEM)
        .execute(&db).await.unwrap();
    atlas["manifest"]["version"] = json!("1.1.0");
    let reel = card(&mut atlas, ITEM);
    reel["revision"] = json!(3);
    reel["data"]["charges"]["maximum"] = json!(5);
    // The rule and table now refer to a new revision of the artifact.
    card(&mut atlas, rule_id)["revision"] = json!(2);
    card(&mut atlas, roll_table)["revision"] = json!(2);
    let next = table.install(atlas).await;
    table.activate(&[next]).await;

    let active = table.entry(ITEM).await;
    assert_eq!(active["releaseId"], json!(next));
    assert_eq!(active["revision"], 3);
    assert_eq!(active["data"]["charges"]["maximum"], 5);
    let previous = table
        .entry(&format!("{ITEM}?releaseId={first}&revision=2"))
        .await;
    assert_eq!(previous["releaseId"], json!(first));
    assert_eq!(previous["revision"], 2);
    assert_eq!(previous["data"]["charges"]["maximum"], 3);
}

fn variant(atlas: &mut Value, original: &str, variant_id: &str, source: &str) -> Value {
    let mut entry = card(atlas, original).clone();
    entry["id"] = json!(variant_id);
    entry["source"] = json!(source);
    entry
}

fn supplement(id: &str, source_id: &str, entries: Vec<Value>) -> Value {
    let mut pack = pack(
        id,
        "1.0.0",
        vec![source(source_id, "2014", source_id)],
        entries,
    );
    pack["manifest"]["dependencies"] = json!([{"id": ATLAS_PACK, "version":"1.0.0"}]);
    pack
}

// #72, #73, #74, #76, #77, #78: imported supplements remain usable in a
// 2024 catalog, with their own identities and exact dependency provenance.
#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn lantern_supplements_resolve_progressions_options_variants_and_feats(db: PgPool) {
    let table = Table::new(&db).await;
    let mut atlas = atlas();
    let base = table.install(atlas.clone()).await;
    let mut latest = atlas.clone();
    latest["manifest"]["version"] = json!("1.1.0");
    assert_ne!(table.install(latest).await, base);
    let subclass_id = "subclass.quill.marker";
    let class_id = "class.quill.stitcher";
    let progression_id = "progression.quill.binding";
    let option_id = "option.quill.dye";
    let feat_id = "feat.quill.revision";
    let creature_id = "creature.quill.moth";
    let second_creature_id = "creature.folio.moth";
    let lineage_id = "lineage.folio.reed";

    let subclass = variant(&mut atlas, "subclass.lantern.indexer", subclass_id, "quill");
    let mut class = variant(&mut atlas, CLASS, class_id, "quill");
    class["data"]["levels"][0]["resources"] = json!([{"target":progression_id}]);
    let progress = variant(
        &mut atlas,
        "progression.lantern.margin",
        progression_id,
        "quill",
    );
    let mut option = variant(&mut atlas, "option.lantern.ink", option_id, "quill");
    option["data"] = json!({
        "prerequisites": [{"kind":"entry","entry":{"target":CLASS}}],
        "grants": [granted("feature.lantern.fold")]
    });
    let mut feat = variant(&mut atlas, "feat.lantern.reread", feat_id, "quill");
    feat["data"]["prerequisites"] = json!([
        {"kind":"level","minimum":5,"class":{"target":CLASS}},
        {"kind":"ability","minimum":12,"ability":"wis"}
    ]);
    feat["relations"] = json!([{"kind":"prerequisite","target":CLASS}]);
    let mut creature = variant(&mut atlas, CREATURE, creature_id, "quill");
    creature["data"]["statBlock"]["hitPoints"] = json!(13);
    creature["relations"] = json!([{"kind":"variantOf","target":CREATURE}]);

    let quill_release = table
        .install(supplement(
            "synthetic.quill",
            "quill",
            vec![subclass, class, progress, option, feat, creature],
        ))
        .await;

    let mut folio_creature = variant(&mut atlas, CREATURE, second_creature_id, "folio");
    folio_creature["data"]["statBlock"]["hitPoints"] = json!(17);
    folio_creature["relations"] = json!([{"kind":"variantOf","target":CREATURE}]);
    let mut lineage = variant(&mut atlas, LINEAGE, lineage_id, "folio");
    lineage["data"]["grants"] = json!([granted("trait.lantern.corner")]);
    lineage["relations"] = json!([{"kind":"variantOf","target":LINEAGE}]);
    let folio_release = table
        .install(supplement(
            "synthetic.folio",
            "folio",
            vec![folio_creature, lineage],
        ))
        .await;
    table.activate(&[base, quill_release, folio_release]).await;

    let subclass = table.entry(subclass_id).await;
    assert_eq!(subclass["releaseId"], json!(quill_release));
    assert_eq!(subclass["data"]["parent"]["target"], CLASS);
    assert_eq!(subclass["data"]["levels"][0]["level"], 5);
    assert_eq!(
        subclass["data"]["levels"][0]["features"][0]["target"],
        "feature.lantern.fold"
    );
    assert_eq!(table.entry(CLASS).await["releaseId"], json!(base));
    assert_eq!(
        table.entry("feature.lantern.fold").await["releaseId"],
        json!(base)
    );

    let option = table.entry(option_id).await;
    assert_eq!(option["data"]["prerequisites"][0]["entry"]["target"], CLASS);
    assert_eq!(
        option["data"]["grants"][0]["entry"]["target"],
        "feature.lantern.fold"
    );

    let class = table.entry(class_id).await;
    assert_eq!(
        class["data"]["levels"][0]["resources"][0]["target"],
        progression_id
    );
    let progress = table.entry(progression_id).await;
    assert_eq!(progress["releaseId"], json!(quill_release));
    assert_eq!(progress["source"], "quill");
    assert_eq!(
        progress["data"]["levels"][1],
        json!({"level":5,"maximum":4})
    );
    assert_eq!(
        progress["data"]["resource"]["target"],
        "resource.lantern.marks"
    );
    assert_eq!(
        table.entry("resource.lantern.marks").await["releaseId"],
        json!(base)
    );

    let hits = table.search("q=Inset+Moth&kind=creature").await;
    assert_eq!(hits["total"], 3);
    for (id, source_id, release, hit_points) in [
        (CREATURE, "lantern", base, 9),
        (creature_id, "quill", quill_release, 13),
        (second_creature_id, "folio", folio_release, 17),
    ] {
        assert!(
            hits["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|entry| entry["id"] == id)
        );
        let creature = table.entry(id).await;
        assert_eq!(creature["source"], source_id);
        assert_eq!(creature["releaseId"], json!(release));
        assert_eq!(creature["data"]["statBlock"]["hitPoints"], hit_points);
    }
    let variant = table.entry(second_creature_id).await;
    assert_eq!(variant["relations"][0]["target"], CREATURE);
    assert_eq!(variant["relations"][0]["releaseId"], json!(base));

    let lineage_hits = table.search("q=Reed+Lineage&kind=lineage").await;
    assert_eq!(lineage_hits["total"], 2);
    let old_lineage = table.entry(LINEAGE).await;
    let new_lineage = table.entry(lineage_id).await;
    assert_eq!(old_lineage["name"], new_lineage["name"]);
    assert_eq!(
        old_lineage["data"]["grants"][0]["entry"]["target"],
        "option.lantern.ink"
    );
    assert_eq!(
        new_lineage["data"]["grants"][0]["entry"]["target"],
        "trait.lantern.corner"
    );
    assert_eq!(new_lineage["relations"][0]["target"], LINEAGE);
    assert_eq!(new_lineage["relations"][0]["releaseId"], json!(base));

    let feat = table.entry(feat_id).await;
    assert_eq!(feat["releaseId"], json!(quill_release));
    assert_eq!(feat["revision"], 1);
    assert_eq!(
        feat["data"]["prerequisites"][0],
        json!({"kind":"level","minimum":5,"class":{"target":CLASS}})
    );
    assert_eq!(
        feat["data"]["prerequisites"][1],
        json!({"kind":"ability","minimum":12,"ability":"wis"})
    );
    assert_eq!(feat["relations"][0]["target"], CLASS);
    assert_eq!(feat["relations"][0]["releaseId"], json!(base));
    assert_eq!(feat["relations"][0]["revision"], 1);
}
