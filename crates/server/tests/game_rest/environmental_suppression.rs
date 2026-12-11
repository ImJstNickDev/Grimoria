use super::{
    magic_suppression::{cast_field, effect_command, fight_command},
    *,
};

const ZONES: &str = "/magic-suppression/zones";
const PLACE: &str = "rule.antimagic-fixture.permanent";
const TABLE: &str = "table.antimagic-fixture.surge";
const CLASS: &str = "class.antimagic-fixture.caster";
const CLASSIC: &str = "spell.antimagic-fixture.classic";
const MODERN: &str = "spell.antimagic-fixture.modern";

pub(super) fn reference(id: &str) -> Value {
    json!({"entryId":id,"packId":"demo.antimagic-fixture","packVersion":"1.0.0","revision":1})
}

pub(super) fn entry(id: &str, kind: &str, data: Value) -> Value {
    json!({"id":id,"kind":kind,"source":"antimagic-fixture","revision":1,"visibility":"public",
        "translations":{"en":{"name":id,"description":"Synthetic qualification source."}},
        "data":data,"relations":[]})
}

pub(super) fn field(scope: &str, modern: bool) -> Value {
    json!({"level":1,"school":"abjuration","castingTime":{"amount":1,"unit":"action"},
        "range":{"kind":"self"},"components":{"verbal":true},"concentration":true,
        "duration":{"kind":"timed","amount":1,"unit":"hour","endsOn":["elapsed","concentration-lost"]},
        "magicSuppression":{"ongoingEffects":scope,"artifactOrDeityExemption":scope,
            "blocksMagicAction":modern,"suppressesSummons":!modern}})
}

async fn install(db: &PgPool, table: &Table) -> Uuid {
    let entries = vec![
        entry(
            PLACE,
            "rule",
            json!({"magicSuppressionZone":{"version":1,"field":{"target":MODERN},"lifetime":{"kind":"permanent"}}}),
        ),
        entry(
            TABLE,
            "table",
            json!({"columns":["d10","Result"],"dice":{"count":1,"sides":10},"physicalLookup":{"version":1},"rows":[
                {"cells":["1–5","No antimagic"],"bounds":{"min":1,"max":5}},
                {"cells":["6–10","Temporary antimagic"],"bounds":{"min":6,"max":10},
                 "magicSuppressionZone":{"version":1,"field":{"target":CLASSIC},"lifetime":{"kind":"tableMinutes","minutes":60}}}
            ]}),
        ),
        entry(CLASSIC, "spell", field("spellAndOtherMagic", false)),
        entry(MODERN, "spell", field("spell", true)),
        entry(
            CLASS,
            "class",
            json!({"levels":[{"level":1}],"spellcasting":{"ability":"wis",
            "castPolicy":{"version":1,"edition":"2024","ritual":"none","focusTags":[]}}}),
        ),
    ];
    install_entries(db, table, entries).await
}

pub(super) async fn install_entries(db: &PgPool, table: &Table, entries: Vec<Value>) -> Uuid {
    sqlx::query("UPDATE grimoria.accounts SET role='owner' WHERE id=$1")
        .bind(table.dm.id)
        .execute(db)
        .await
        .unwrap();
    let pack = json!({"manifest":{"schemaVersion":1,"id":"demo.antimagic-fixture","name":"Antimagic fixture","version":"1.0.0",
        "sources":[{"id":"antimagic-fixture","name":"Synthetic sources","family":"demo","edition":"2024"}],
        "languages":["en"],"dependencies":[]},"entries":entries});
    let response = table
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/admin/catalog/install")
                .header(header::COOKIE, &table.dm.cookie)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(pack.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let value: Value =
        serde_json::from_slice(&to_bytes(response.into_body(), 1024 * 1024).await.unwrap())
            .unwrap();
    assert_eq!(status, 200, "{value}");
    let release = serde_json::from_value(value["releaseId"].clone()).unwrap();
    let (status, lock) = table
        .request(
            &table.dm,
            Method::PUT,
            "/catalog/lock",
            Some(&json!({
                "ruleset":"2024","releaseIds":[release],"expectedReleaseIds":[]
            })),
        )
        .await;
    assert_eq!(status, 200, "{lock}");
    release
}

pub(super) async fn get(table: &Table, actor: &Actor, path: &str) -> Value {
    let (status, out) = table.request(actor, Method::GET, path, None).await;
    assert_eq!(status, 200, "{out}");
    out
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn attests_exact_environmental_sources_and_restores_only_the_zone_that_ends(db: PgPool) {
    let table = Table::new(&db).await;
    let release = install(&db, &table).await;
    let recipient = table.character(&db, &table.other, 20).await;
    let caster = table.character(&db, &table.player, 18).await;
    let sheet = format!("/characters/{recipient}/effects");
    assert_eq!(
        table
            .request(&table.other, Method::GET, ZONES, None)
            .await
            .0,
        403
    );
    let view = get(&table, &table.dm, ZONES).await;
    assert_eq!(view["sources"].as_array().unwrap().len(), 2);
    let command = |operation: Value| {
        json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedSessionId":table.session,
        "expectedMembershipEpoch":view["membershipEpoch"],"operation":operation})
    };
    let attest = |source, total| {
        command(
            json!({"kind":"attest","source":reference(source),"name":source,"physicalTotal":total}),
        )
    };
    let send = async |actor: &Actor, input: &Value| {
        table.request(actor, Method::POST, ZONES, Some(input)).await
    };
    assert_eq!(send(&table.other, &attest(PLACE, None)).await.0, 403);
    assert_eq!(send(&table.dm, &attest(TABLE, None)).await.0, 400);
    assert_eq!(send(&table.dm, &attest(TABLE, Some(5))).await.0, 409);
    assert_eq!(send(&table.dm, &attest(TABLE, Some(11))).await.0, 400);
    let mut stale = attest(PLACE, None);
    stale["operation"]["source"]["revision"] = json!(2);
    assert_eq!(send(&table.dm, &stale).await.0, 404);
    assert_eq!(get(&table, &table.dm, ZONES).await["active"], json!([]));

    let permanent = attest(PLACE, None);
    let (status, active) = send(&table.dm, &permanent).await;
    assert_eq!(status, 200, "{active}");
    assert_eq!(
        send(&table.dm, &permanent).await,
        (StatusCode::OK, active.clone())
    );
    let permanent = &active["zoneId"];
    let (status, active) = send(&table.dm, &attest(TABLE, Some(6))).await;
    assert_eq!(status, 200, "{active}");
    let temporary = &active["zoneId"];
    let view = get(&table, &table.dm, ZONES).await;
    assert_eq!(view["active"].as_array().unwrap().len(), 2);
    assert!(view["active"].as_array().unwrap().iter().any(|zone| {
        zone["id"] == *temporary && zone["durationMinutes"] == 60 && zone["physicalTotal"] == 6
    }));

    let template = fight_command(
        &table,
        "saveDefinition",
        json!({"title":"Incontro nel luogo","mode":"public",
        "creatures":[{"name":"Guardia","kind":"enemy","quantity":1,"maxHp":24}]}),
    )
    .await;
    fight_command(&table, "startEncounter", json!({"definitionId":template["id"],"definitionRevision":template["revision"],"characters":[recipient]})).await;
    let fight = get(&table, &table.dm, "/combat").await;
    let creature = fight["active"]["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == "Guardia")
        .unwrap()["id"]
        .clone();
    for zone in [permanent, temporary] {
        effect_command(&table,&sheet,json!({"kind":"setSuppression","sourceId":zone,"target":{"kind":"character"},"enabled":true})).await;
        fight_command(
            &table,
            "magicSuppression",
            json!({"participantId":creature,"sourceId":zone,
            "target":{"kind":"creature"},"enabled":true}),
        )
        .await;
    }
    let visible = get(&table, &table.other, &sheet).await;
    assert_eq!(visible["magicBlocked"], true);
    assert_eq!(visible["magicActionBlocked"], true);
    assert!(visible.get("suppressionSources").is_none());

    for source in [CLASS, MODERN] {
        sqlx::query("INSERT INTO grimoria.catalog_references (id,campaign_id,account_id,character_id,consumer,release_id,entry_id,revision)
          VALUES ($1,$2,$3,$4,'character-test',$5,$6,1)")
            .bind(Uuid::new_v4()).bind(table.campaign).bind(table.player.id).bind(caster)
            .bind(release).bind(source).execute(&db).await.unwrap();
    }
    let slot = Uuid::new_v4();
    sqlx::query("UPDATE grimoria.character_sheets SET build=$2,evaluation=$3,state=state||$4 WHERE character_id=$1")
        .bind(caster).bind(json!({"classes":[reference(CLASS)]}))
        .bind(json!({"spellSelectionTracks":{format!("{CLASS}@demo.antimagic-fixture@1.0.0@1/spells-prepared"):[reference(MODERN)]}}))
        .bind(json!({"resources":[{"id":slot,"kind":"spellSlot","slotLevel":1,"current":1,"maximum":1}]}))
        .execute(&db).await.unwrap();
    let cast = cast_field(
        &table,
        &table.player,
        caster,
        &reference(MODERN),
        &reference(CLASS),
        slot,
        false,
    )
    .await;
    let contact: Value = sqlx::query_scalar("SELECT suppression_contacts FROM grimoria.magic_casts WHERE campaign_id=$1 AND character_id=$2")
        .bind(table.campaign).bind(caster).fetch_one(&db).await.unwrap();
    let character_zones = contact["characters"][recipient.to_string()]
        .as_array()
        .unwrap();
    let creature_zones = contact["creatures"][creature.as_str().unwrap()]
        .as_array()
        .unwrap();
    assert_eq!(character_zones.len(), 2);
    assert_eq!(creature_zones.len(), 2);
    assert!(
        [character_zones, creature_zones]
            .iter()
            .all(|zones| zones.contains(permanent) && zones.contains(temporary))
    );

    let end = |zone, elapsed| command(json!({"kind":"end","zoneId":zone,"elapsedMinutes":elapsed}));
    assert_eq!(send(&table.dm, &end(temporary, Some(59))).await.0, 400);
    assert_eq!(send(&table.dm, &end(temporary, None)).await.0, 400);
    let end_permanent = end(permanent, None);
    let (status, result) = send(&table.dm, &end_permanent).await;
    assert_eq!(status, 200, "{result}");
    assert_eq!(
        send(&table.dm, &end_permanent).await,
        (StatusCode::OK, result)
    );
    let visible = get(&table, &table.other, &sheet).await;
    assert_eq!(visible["magicBlocked"], true);
    assert_eq!(visible["magicActionBlocked"], false);
    let fight = get(&table, &table.dm, "/combat").await;
    let row = fight["active"]["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == creature)
        .unwrap();
    assert_eq!(row["antimagicZones"], json!([temporary]));

    assert_eq!(send(&table.dm, &end(temporary, Some(60))).await.0, 200);
    assert_eq!(get(&table, &table.dm, ZONES).await["active"], json!([]));
    let visible = get(&table, &table.other, &sheet).await;
    assert_eq!(visible["magicBlocked"], false);
    let fight = get(&table, &table.dm, "/combat").await;
    let row = fight["active"]["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == creature)
        .unwrap();
    assert!(row.get("antimagicZones").is_none());
    let cast_focus = get(
        &table,
        &table.player,
        &format!("/characters/{caster}/effects"),
    )
    .await;
    assert_eq!(cast_focus["concentration"]["id"], cast);
}
