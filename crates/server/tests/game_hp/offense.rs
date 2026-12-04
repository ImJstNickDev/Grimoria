use super::*;

const PACK: &str = "synthetic.offense";
const WEAPON: &str = "weapon.offense.staff";
const UNOWNED: &str = "weapon.offense.not-owned";
const CANTRIP: &str = "spell.offense.ember";
const HIDDEN: &str = "spell.offense.hidden";
const LEVELED: &str = "spell.offense.level-one";
const DAMAGE: &str = "damage-type.offense.fire";
const TRAINING: &str = "proficiency.offense.simple";
const CLASS: &str = "class.offense.caster";

fn reference(entry: &str) -> Value {
    json!({"packId":PACK,"packVersion":"1.0.0","entryId":entry,"revision":1})
}

pub(super) async fn seed_entries(db: &PgPool, fixture: &Fixture) {
    let release = Uuid::new_v4();
    let pack = Uuid::new_v4();
    sqlx::query("INSERT INTO grimoria.catalog_packs (id,pack_id) VALUES ($1,$2)")
        .bind(pack)
        .bind(PACK)
        .execute(db)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_releases (id,pack_key,pack_id,version,name,manifest,digest)
         VALUES ($1,$2,$3,'1.0.0','Sintetico','{}',repeat('0',64))",
    )
    .bind(release)
    .bind(pack)
    .bind(PACK)
    .execute(db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_sources (release_id,source_id,name,edition,family)
         VALUES ($1,'synthetic','Fonte sintetica','2024','phb')",
    )
    .bind(release)
    .execute(db)
    .await
    .unwrap();
    let damage = json!([{"dice":{"count":1,"sides":6},"type":{"target":DAMAGE}}]);
    for (id, kind, name, visibility, data) in [
        (
            DAMAGE,
            "damage-type",
            "Fuoco sintetico",
            "public",
            json!({}),
        ),
        (
            WEAPON,
            "weapon",
            "Bastone sintetico",
            "public",
            json!({"damage":damage,"tags":["m"],"category":"simple"}),
        ),
        (
            UNOWNED,
            "weapon",
            "Arma non posseduta",
            "public",
            json!({"damage":damage,"tags":["m"]}),
        ),
        (
            CANTRIP,
            "spell",
            "Favilla sintetica",
            "public",
            json!({"level":0,"damage":damage,"save":{"ability":"dex","success":"negates"}}),
        ),
        (
            HIDDEN,
            "spell",
            "Trucchetto riservato",
            "dm",
            json!({"level":0,"damage":damage}),
        ),
        (
            LEVELED,
            "spell",
            "Incantesimo di livello uno",
            "public",
            json!({"level":1,"damage":damage}),
        ),
        (
            TRAINING,
            "proficiency",
            "Armi semplici",
            "public",
            json!({"category":"weapon","weaponCategories":["simple"]}),
        ),
        (
            CLASS,
            "class",
            "Mago sintetico",
            "public",
            json!({"spellcasting":{"ability":"int"}}),
        ),
    ] {
        sqlx::query(
            "INSERT INTO grimoria.catalog_revisions (pack_key,entry_id,revision,fingerprint)
             VALUES ($1,$2,1,'synthetic')",
        )
        .bind(pack)
        .bind(id)
        .execute(db)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO grimoria.catalog_entries
             (release_id,pack_key,entry_id,source_id,kind,revision,fingerprint,visibility,entry)
             VALUES ($1,$2,$3,'synthetic',$4,1,'synthetic',$5,$6)",
        )
        .bind(release)
        .bind(pack)
        .bind(id)
        .bind(kind)
        .bind(visibility)
        .bind(json!({"data":data}))
        .execute(db)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO grimoria.catalog_translations (release_id,entry_id,language,name,description,aliases)
             VALUES ($1,$2,'en',$3,'Contenuto sintetico','{}')",
        ).bind(release).bind(id).bind(name).execute(db).await.unwrap();
        sqlx::query(
            "INSERT INTO grimoria.catalog_references (id,campaign_id,account_id,character_id,consumer,release_id,entry_id,revision)
             VALUES ($1,$2,$3,$4,'character-test',$5,$6,1)",
        ).bind(Uuid::new_v4()).bind(fixture.campaign).bind(fixture.player.id)
            .bind(fixture.character).bind(release).bind(id).execute(db).await.unwrap();
        if data.get("damage").is_some() {
            sqlx::query(
                "INSERT INTO grimoria.catalog_relations (release_id,entry_id,kind,target_release_id,target_entry_id)
                 VALUES ($1,$2,'references',$1,$3)",
            ).bind(release).bind(id).bind(DAMAGE).execute(db).await.unwrap();
        }
    }

    let statistic = |value: i32| json!({"base":value,"value":value,"unit":null,"contributions":[],"overrideValue":null});
    sqlx::query("UPDATE grimoria.character_sheets SET state=state || $2, evaluation=$3 WHERE character_id=$1")
        .bind(fixture.character)
        .bind(json!({"items":[{"quantity":1,"reference":reference(WEAPON)}],
                     "references":[reference(CANTRIP),reference(HIDDEN),reference(LEVELED)]}))
        .bind(json!({
            "stats": {
                "values":{"ability.str.modifier":statistic(-1),"ability.int.modifier":statistic(3),
                          "proficiency.bonus":statistic(2)},
                "proficiencies":[{"key":TRAINING,"entry":reference(TRAINING),"sources":[reference(CLASS)]}],
            },
            "grantedSpells":[{"entry":reference(CANTRIP),"source":reference(CLASS)}],
        }))
        .execute(db).await.unwrap();
}

fn candidate<'a>(view: &'a Value, entry_id: &str) -> &'a Value {
    view["eligibleFavorites"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["reference"]["entryId"] == entry_id)
        .unwrap()
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn runtime_favorites_persist_only_for_accessible_owned_offense(db: PgPool) {
    let fixture = Fixture::new(&db, json!({"current":12,"maximum":12})).await;
    seed_entries(&db, &fixture).await;
    fixture.post(&fixture.dm, "/sessions", json!({})).await;
    let path = format!("/characters/{}/runtime", fixture.character);

    let initial = fixture.get(&fixture.player, &path).await;
    assert_eq!(initial["favorites"], json!([]));
    assert_eq!(initial["eligibleFavorites"].as_array().unwrap().len(), 2);
    let staff = candidate(&initial, WEAPON);
    let spark = candidate(&initial, CANTRIP);
    assert_eq!(staff["kind"], "weapon");
    assert_eq!(staff["attackBonus"], 1);
    assert_eq!(
        staff["damage"],
        json!([{"formula":"1d6","damageType":"Fuoco sintetico"}])
    );
    assert_eq!(spark["kind"], "cantrip");
    assert_eq!(spark["saveDc"], 13);
    assert_eq!(spark["saveAbility"], "dex");

    let dm_view = fixture.get(&fixture.second_dm, &path).await;
    let hidden = candidate(&dm_view, HIDDEN);
    let unauthorized = command(
        &initial,
        json!({
            "kind":"setFavorite","favoriteId":hidden["id"],"selected":true
        }),
    );
    assert_eq!(
        fixture
            .request(&fixture.player, Method::POST, &path, unauthorized)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        fixture
            .request(&fixture.other, Method::GET, &path, Value::Null)
            .await
            .0,
        StatusCode::NOT_FOUND
    );

    let choose = |row: &Value, selected| json!({"kind":"setFavorite","favoriteId":row["id"],"selected":selected});
    let select_weapon = command(&initial, choose(staff, true));
    let created = fixture
        .post(&fixture.player, &path, select_weapon.clone())
        .await;
    let retried = fixture.post(&fixture.player, &path, select_weapon).await;
    assert_eq!(created, retried);
    let reloaded = fixture.get(&fixture.player, &path).await;
    assert_eq!(reloaded["favorites"], json!([staff]));
    fixture
        .post(
            &fixture.player,
            &path,
            command(&reloaded, choose(spark, true)),
        )
        .await;
    let both = fixture.get(&fixture.player, &path).await;
    assert_eq!(both["favorites"].as_array().unwrap().len(), 2);
    fixture
        .post(&fixture.player, &path, command(&both, choose(staff, false)))
        .await;
    let removed = fixture.get(&fixture.player, &path).await;
    assert_eq!(removed["favorites"], json!([spark]));
    assert_eq!(candidate(&removed, WEAPON), staff);

    let view = fixture.get(&fixture.second_dm, &path).await;
    assert!(!view["capabilities"]["setFavorite"].as_bool().unwrap());
    assert_eq!(
        fixture
            .request(
                &fixture.second_dm,
                Method::POST,
                &path,
                command(&view, choose(staff, true))
            )
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    let timeline = fixture
        .get(
            &fixture.player,
            &format!("/history?characterId={}", fixture.character),
        )
        .await;
    assert_eq!(timeline["events"].as_array().unwrap().len(), 3);
    assert!(
        timeline["events"]
            .as_array()
            .unwrap()
            .iter()
            .all(|e| e["kind"] == "character.favorite_changed")
    );
}
