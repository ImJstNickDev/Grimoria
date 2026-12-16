use super::qualified::{Catalog, reference};
use super::*;

struct Casting<'a> {
    table: &'a Table,
    path: String,
    spell: Value,
}

impl<'a> Casting<'a> {
    fn new(table: &'a Table, character: Uuid, spell: &str) -> Self {
        Self {
            table,
            path: format!("/characters/{character}/magic"),
            spell: reference(spell, 1),
        }
    }

    async fn options(&self, actor: &Actor) -> Value {
        let (status, view) = self
            .table
            .request(
                actor,
                Method::POST,
                &format!("{}/options", self.path),
                Some(&json!({"spell":self.spell})),
            )
            .await;
        assert_eq!(status, 200, "{view}");
        view
    }

    async fn preview(&self, actor: &Actor, choice: &Value) -> (StatusCode, Value) {
        self.table
            .request(
                actor,
                Method::POST,
                &format!("{}/preview", self.path),
                Some(&json!({"selection":choice})),
            )
            .await
    }

    async fn command(&self, actor: &Actor, input: &Value) -> (StatusCode, Value) {
        self.table
            .request(
                actor,
                Method::POST,
                &format!("{}/commands", self.path),
                Some(input),
            )
            .await
    }

    async fn prepare(&self, actor: &Actor, choice: &Value) -> Value {
        let view = self.options(actor).await;
        let mut input = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),"expectedRevision":view["revision"],
            "expectedMembershipEpoch":view["membershipEpoch"],"expectedSessionId":self.table.session,
            "operation":{"kind":"prepare","selection":choice,"expectedTurn":view["expectedTurn"],
                "expectedConcentrationId":view["concentrationId"]}});
        let (status, prepared) = self.command(actor, &input).await;
        assert_eq!(status, 200, "{prepared}");
        input["commandId"] = json!(Uuid::new_v4());
        input["operation"] = json!({"kind":"confirm","intentId":prepared["intentId"],"intentRevision":1,
            "replaceConcentration":view["concentrationId"].is_string()});
        input
    }
}

async fn relate(db: &PgPool, catalog: &Catalog, from: &str, path: &str, to: &str) {
    sqlx::query("INSERT INTO grimoria.catalog_relations(release_id,entry_id,kind,target_release_id,target_entry_id)
        VALUES($1,$2,$3,$1,$4)").bind(catalog.release).bind(from).bind(path).bind(to).execute(db).await.unwrap();
}

async fn rest(table: &Table, character: Uuid, kind: &str) {
    let input = table.declaration(&[character], kind).await;
    let (status, result) = table
        .request(&table.dm, Method::POST, "/rests", Some(&input))
        .await;
    assert_eq!(status, 200, "{result}");
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn pact_cast_payments_are_atomic_and_recover_on_their_own_cadences(db: PgPool) {
    let table = Table::new(&db).await;
    let character = table.character(&db, &table.player, 18).await;
    let catalog = Catalog::install(&db, &table).await;
    let spell = "spell.phb-2024.fixture-flexing-light";
    let class = "class.phb-2024.fixture-stargazer";
    let first = "option.phb-2024.fixture-first-casting";
    let second = "option.phb-2024.fixture-second-casting";
    let first_use = "resource.phb-2024.fixture-first-use";
    let second_use = "resource.phb-2024.fixture-second-use";
    let grant = |cost| {
        json!({"spellGrants":[{"version":1,"target":spell,"class":{"target":class},"minLevel":2,
        "edition":"2014","ability":"cha","resource":{"target":cost},"slotPayment":"pact","castWithSlots":false,
        "freeComponents":"normal","freeConcentration":"normal"}]})
    };
    let use_rule = json!({"maximum":1,"recovery":"long-rest","restRecovery":"full","unit":"uses"});
    for (id, kind, data) in [
        (class, "class", json!({})),
        (first_use, "resource", use_rule.clone()),
        (second_use, "resource", use_rule),
        (
            spell,
            "spell",
            json!({"level":1,"range":{"kind":"self"},"castingTime":{"amount":1,"unit":"action"},
            "duration":{"kind":"instantaneous"},"concentration":false,"components":{"verbal":true,"material":{"text":"Una fibra"}},
            "castFormula":{"version":1,"kind":"healing","scale":"castLevel","addCastingModifier":false,
                "steps":[{"at":1,"count":1,"sides":6},{"at":2,"count":2,"sides":6}]}}),
        ),
        (first, "option", grant(first_use)),
        (second, "option", grant(second_use)),
    ] {
        catalog.entry(&db, id, kind, 1, data, true).await;
        catalog.pin(&db, &table, character, id, 1).await;
    }
    for (invocation, use_id) in [(first, first_use), (second, second_use)] {
        relate(&db, &catalog, invocation, "/spellGrants/0/target", spell).await;
        relate(
            &db,
            &catalog,
            invocation,
            "/spellGrants/0/class/target",
            class,
        )
        .await;
        relate(
            &db,
            &catalog,
            invocation,
            "/spellGrants/0/resource/target",
            use_id,
        )
        .await;
    }
    let [
        pact_pool,
        standard_pool,
        foreign_pact,
        first_pool,
        second_pool,
    ] = std::array::from_fn(|_| Uuid::new_v4());
    let acquisition = |entry| json!({"benefit":{"kind":"entry","entry":reference(entry,1)}});
    let derived = |key, entry: Option<&str>, maximum, rank: Option<u8>, sources: Vec<Value>| {
        json!({
        "key":key,"entry":entry.map(|e|reference(e,1)),"maximum":maximum,"spellLevel":rank,"sources":sources})
    };
    let usage = |pool, entry| json!({"id":pool,"key":entry,"kind":"class","reference":reference(entry,1),"maximum":1,"current":1});
    sqlx::query("UPDATE grimoria.character_sheets SET build=$2,evaluation=$3,state=state||$4 WHERE character_id=$1")
        .bind(character).bind(json!({"classes":[reference(class,1),reference(class,1),reference(class,1)]}))
        .bind(json!({"grants":[acquisition(first),acquisition(second)],"stats":{"resources":[
            derived("pact-magic.slots",None,2,Some(2),vec![reference(class,1)]),
            derived(first_use,Some(first_use),1,None,vec![reference(first,1)]),
            derived(second_use,Some(second_use),1,None,vec![reference(second,1)])]}}))
        .bind(json!({"resources":[
            {"id":pact_pool,"key":"pact-magic.slots","kind":"pactSlot","maximum":2,"current":2,"slotLevel":2},
            {"id":standard_pool,"key":"standard.slots","kind":"spellSlot","maximum":1,"current":1,"slotLevel":2},
            {"id":foreign_pact,"key":"foreign.slots","kind":"pactSlot","maximum":1,"current":1,"slotLevel":2},
            usage(first_pool,first_use),usage(second_pool,second_use)]}))
        .execute(&db).await.unwrap();
    let caster = Casting::new(&table, character, spell);
    let rows = caster.options(&table.player).await["options"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert!(rows.iter().all(|row| row["mode"] == "pact"
        && row["level"] == 2
        && row["resourceId"] == json!(pact_pool)));
    assert_eq!(
        rows[0]["additionalCosts"][0],
        json!({"resourceId":first_pool,"cost":1,"remaining":1,"name":first_use})
    );
    let choice = |origin, pool, attest| {
        json!({"spell":caster.spell,"source":reference(origin,1),"mode":"pact",
        "level":2,"resourceId":pool,"targets":[{"kind":"self"}],"attestations":{"voice":true,"hands":true,"material":attest}})
    };
    assert_eq!(
        caster
            .preview(&table.player, &choice(first, standard_pool, true))
            .await
            .0,
        409
    );
    assert_eq!(
        caster
            .preview(&table.player, &choice(first, foreign_pact, true))
            .await
            .0,
        409
    );
    let (_, incomplete) = caster
        .preview(&table.player, &choice(first, pact_pool, false))
        .await;
    assert_eq!(incomplete["ready"], false, "{incomplete}");
    let valid = choice(first, pact_pool, true);
    let (_, preview) = caster.preview(&table.player, &valid).await;
    assert_eq!(preview["ready"], true, "{preview}");
    assert_eq!(preview["option"]["formula"]["count"], 2);
    let command = caster.prepare(&table.player, &valid).await;
    let retry = caster.prepare(&table.player, &valid).await;
    let (one, two) = tokio::join!(
        caster.command(&table.player, &command),
        caster.command(&table.player, &retry)
    );
    let (receipt, duplicate, stale) = if one.0 == 200 {
        (one, &command, two)
    } else {
        (two, &retry, one)
    };
    assert_eq!(receipt.0, 200, "{}", receipt.1);
    assert_eq!(stale.0, 409, "{}", stale.1);
    assert_eq!(caster.command(&table.player, duplicate).await, receipt);
    let state = async || -> Vec<i64> {
        let resources: Value = sqlx::query_scalar(
            "SELECT state->'resources' FROM grimoria.character_sheets WHERE character_id=$1",
        )
        .bind(character)
        .fetch_one(&db)
        .await
        .unwrap();
        resources
            .as_array()
            .unwrap()
            .iter()
            .map(|pool| pool["current"].as_i64().unwrap())
            .collect()
    };
    assert_eq!(state().await, vec![1, 1, 1, 0, 1]);
    let (_, depleted) = caster.preview(&table.player, &valid).await;
    let (_, independent) = caster
        .preview(&table.player, &choice(second, pact_pool, true))
        .await;
    assert_eq!(depleted["ready"], false, "{depleted}");
    assert_eq!(independent["ready"], true, "{independent}");
    rest(&table, character, "short").await;
    assert_eq!(state().await, vec![2, 1, 1, 0, 1]);
    rest(&table, character, "long").await;
    assert_eq!(state().await, vec![2, 1, 1, 1, 1]);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn targeted_cast_uses_follow_individuals_outside_initiative_and_through_rest(db: PgPool) {
    let table = Table::new(&db).await;
    let character = table.character(&db, &table.player, 18).await;
    let catalog = Catalog::install(&db, &table).await;
    let source = "option.phb-2024.fixture-binding";
    let spell = "spell.phb-2024.fixture-shackles";
    for (id, kind, data) in [
        (
            source,
            "option",
            json!({"spellGrants":[{"version":1,"target":spell,"minLevel":1,"freeLevel":1,
            "edition":"2014","ability":"cha","castWithSlots":false,"freeComponents":"without-material","freeConcentration":"normal",
            "targetUsage":{"creatureTypes":["celestial","elemental","fiend"]}}]}),
        ),
        (
            spell,
            "spell",
            json!({"level":1,"range":{"kind":"distance","feet":60},"castingTime":{"amount":1,"unit":"action"},
            "duration":{"kind":"instantaneous"},"concentration":false,"components":{"verbal":true,"material":{"text":"Un filo"}}}),
        ),
    ] {
        catalog.entry(&db, id, kind, 1, data, true).await;
        catalog.pin(&db, &table, character, id, 1).await;
    }
    relate(&db, &catalog, source, "/spellGrants/0/target", spell).await;
    sqlx::query("UPDATE grimoria.character_sheets SET evaluation=$2 WHERE character_id=$1")
        .bind(character)
        .bind(json!({"grants":[{"benefit":{"kind":"entry","entry":reference(source,1)}}]}))
        .execute(&db)
        .await
        .unwrap();
    let [first, second, wrong] = std::array::from_fn(|_| Uuid::new_v4());
    let [first_alias, second_alias, wrong_alias, newer_alias] =
        std::array::from_fn::<_, 4, _>(|_| Uuid::new_v4());
    let creature = |id, alias, kind| {
        json!({"kind":"enemy","id":id,"presentationId":alias,"name":"Custode",
        "statBlock":{"type":kind},"hp":10})
    };
    let archive = async |creatures: Vec<Value>| {
        sqlx::query(
            "INSERT INTO grimoria.combat_encounters(id,campaign_id,session_id,state,ended_at)
            VALUES($1,$2,$3,$4,clock_timestamp())",
        )
        .bind(Uuid::new_v4())
        .bind(table.campaign)
        .bind(table.session)
        .bind(json!({"participants":creatures,"title":"Scena sintetica"}))
        .execute(&db)
        .await
        .unwrap();
    };
    archive(vec![
        creature(first, first_alias, "elemental"),
        creature(second, second_alias, "celestial or fiend"),
        creature(wrong, wrong_alias, "beast"),
    ])
    .await;
    let caster = Casting::new(&table, character, spell);
    let targets = caster.options(&table.dm).await["targets"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(
        targets.iter().filter(|row| row["tracked"] == true).count(),
        3
    );
    assert!(!targets.iter().any(|row| row["id"] == json!(first)));
    assert!(
        !caster.options(&table.player).await["targets"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["tracked"] == true)
    );
    let choice = |id, present| {
        json!({"spell":caster.spell,"source":reference(source,1),"mode":"resource","level":1,
        "targets":[{"kind":"creature","id":id}],"attestations":{"voice":true,"trackedCreaturePresent":present}})
    };
    let detailed = choice(first_alias, true);
    assert_eq!(caster.preview(&table.player, &detailed).await.0, 404);
    assert_eq!(caster.preview(&table.dm, &choice(first, true)).await.0, 404);
    let (_, insufficient) = caster.preview(&table.dm, &choice(first_alias, false)).await;
    assert_eq!(insufficient["ready"], false, "{insufficient}");
    let (_, wrong_type) = caster.preview(&table.dm, &choice(wrong_alias, true)).await;
    assert_eq!(wrong_type["ready"], false, "{wrong_type}");
    let (_, eligible) = caster.preview(&table.dm, &detailed).await;
    assert_eq!(eligible["ready"], true, "{eligible}");
    assert!(eligible["option"]["components"]["material"].is_null());
    let input = caster.prepare(&table.dm, &detailed).await;
    let receipt = caster.command(&table.dm, &input).await;
    assert_eq!(receipt.0, 200, "{}", receipt.1);
    assert_eq!(caster.command(&table.dm, &input).await, receipt);
    let (_, spent) = caster.preview(&table.dm, &detailed).await;
    assert_eq!(spent["ready"], false, "{spent}");
    let (_, other) = caster.preview(&table.dm, &choice(second_alias, true)).await;
    assert_eq!(other["ready"], true, "{other}");
    archive(vec![creature(first, newer_alias, "elemental")]).await;
    assert_eq!(caster.preview(&table.dm, &detailed).await.0, 404);
    let latest = choice(newer_alias, true);
    let (_, same) = caster.preview(&table.dm, &latest).await;
    assert_eq!(same["ready"], false, "{same}");
    rest(&table, character, "short").await;
    assert_eq!(caster.preview(&table.dm, &latest).await.1["ready"], false);
    rest(&table, character, "long").await;
    assert_eq!(caster.preview(&table.dm, &latest).await.1["ready"], true);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn indistinguishable_target_attempts_pay_the_same_cost_and_resolve_privately(db: PgPool) {
    let table = Table::new(&db).await;
    let character = table.character(&db, &table.player, 18).await;
    let catalog = Catalog::install(&db, &table).await;
    let source = "option.phb-2024.fixture-targeting";
    let spell = "spell.phb-2024.fixture-haze";
    let good = "creature.phb-2024.fixture-spirit";
    let bad = "creature.phb-2024.fixture-animal";
    for (id, kind, data) in [
        (
            source,
            "option",
            json!({"spellGrants":[{"version":1,"target":spell,"minLevel":1,"freeLevel":1,
            "edition":"2014","ability":"cha","castWithSlots":true,"freeComponents":"without-material","freeConcentration":"normal",
            "targetUsage":{"creatureTypes":["celestial"]}}]}),
        ),
        (
            spell,
            "spell",
            json!({"level":1,"range":{"kind":"distance","feet":60},"castingTime":{"amount":1,"unit":"action"},
            "duration":{"kind":"timed","amount":1,"unit":"minute"},"concentration":false,"components":{"verbal":true},
            "rules":{"version":1,"trigger":"effectApplied","contributions":[{"stat":"movement.all","operation":"add",
                "value":{"op":"constant","value":-10}}]}}),
        ),
        (
            good,
            "creature",
            json!({"statBlock":{"type":"celestial","hitPoints":14}}),
        ),
        (
            bad,
            "creature",
            json!({"statBlock":{"type":"beast","hitPoints":14}}),
        ),
    ] {
        catalog.entry(&db, id, kind, 1, data, true).await;
        if kind != "creature" {
            catalog.pin(&db, &table, character, id, 1).await;
        }
    }
    relate(&db, &catalog, source, "/spellGrants/0/target", spell).await;
    let slot = Uuid::new_v4();
    sqlx::query(
        "UPDATE grimoria.character_sheets SET evaluation=$2,state=state||$3 WHERE character_id=$1",
    )
    .bind(character)
    .bind(json!({"grants":[{"benefit":{"kind":"entry","entry":reference(source,1)}}]}))
    .bind(
        json!({"resources":[{"id":slot,"kind":"spellSlot","slotLevel":1,"maximum":3,"current":3}]}),
    )
    .execute(&db)
    .await
    .unwrap();
    let combat = async |actor: &Actor| -> Value {
        let (status, view) = table.request(actor, Method::GET, "/combat", None).await;
        assert_eq!(status, 200, "{view}");
        view
    };
    let command = async |kind, payload: Value| {
        let view = combat(&table.dm).await;
        let body = json!({"commandId":Uuid::new_v4(),"protocolVersion":1,"kind":kind,"payload":payload,
            "encounterId":view["active"]["id"],"expectedRevision":view["active"]["revision"].as_i64().unwrap_or(0),
            "expectedSessionId":view["sessionId"],"expectedMembershipEpoch":view["membershipEpoch"]});
        let (status, result) = table
            .request(&table.dm, Method::POST, "/combat/commands", Some(&body))
            .await;
        assert_eq!(status, 200, "{result}");
    };
    let seed = |entry| {
        json!({"name":"Custode","kind":"enemy","quantity":1,"visibility":{"initiative":true,"identity":true},
        "reference":{"entryId":entry,"revision":1,"releaseId":catalog.release}})
    };
    command("startEncounter",json!({"title":"Prova riservata","mode":"public","characters":[character],"creatures":[seed(good),seed(bad)]})).await;
    let initial = combat(&table.dm).await;
    for (index, row) in initial["active"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
    {
        command("initiative", json!({"rowId":row["id"],"total":20-index})).await;
    }
    command("startTurns", json!({})).await;
    let master = combat(&table.dm).await;
    let select_creature = |origin: &str| {
        master["active"]["participants"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["reference"]["entryId"] == origin)
            .unwrap()
    };
    let [eligible, invalid] = [select_creature(good), select_creature(bad)];
    let choice = |id: &Value, paid: bool| {
        json!({"spell":reference(spell,1),"source":reference(source,1),
        "mode":if paid {"slot"} else {"resource"},"level":1,"resourceId":paid.then_some(slot),
        "turnPool":"action","targets":[{"kind":"creature","id":id}],"attestations":{"voice":true}})
    };
    let caster = Casting::new(&table, character, spell);
    let good_choice = choice(&eligible["presentationId"], true);
    let bad_choice = choice(&invalid["presentationId"], true);
    let (_, mut a) = caster.preview(&table.player, &good_choice).await;
    let (_, mut b) = caster.preview(&table.player, &bad_choice).await;
    assert_eq!(a["ready"], true, "{a}");
    a["targets"][0]["id"] = Value::Null;
    b["targets"][0]["id"] = Value::Null;
    assert_eq!(a, b);
    assert_eq!(caster.preview(&table.dm, &bad_choice).await.0, 404);
    let (_, private_preview) = caster
        .preview(&table.dm, &choice(&invalid["id"], true))
        .await;
    assert_eq!(private_preview["ready"], false, "{private_preview}");
    let balance = async || -> i64 {
        sqlx::query_scalar("SELECT (state #>> '{resources,0,current}')::integer::bigint FROM grimoria.character_sheets WHERE character_id=$1")
            .bind(character).fetch_one(&db).await.unwrap()
    };
    let mut ids = Vec::new();
    for (selected, left, verdict) in [
        (&good_choice, 2, "eligible"),
        (&bad_choice, 1, "invalid"),
        (&good_choice, 0, "spent"),
    ] {
        let input = caster.prepare(&table.player, selected).await;
        let result = caster.command(&table.player, &input).await;
        assert_eq!(result.0, 200, "{}", result.1);
        assert_eq!(result.1["status"], "confirmed");
        assert!(result.1.get("targetDisposition").is_none());
        assert_eq!(caster.command(&table.player, &input).await, result);
        assert_eq!(balance().await, left);
        let intent = result.1["intentId"].clone();
        let (_, private) = table.request(&table.dm, Method::GET, "/magic", None).await;
        let row = private["casts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == intent)
            .unwrap();
        assert_eq!(row["targetDisposition"], verdict);
        let path = format!("/magic/{}/effects", intent.as_str().unwrap());
        let (status, effects) = table.request(&table.dm, Method::GET, &path, None).await;
        assert_eq!(status, 200, "{effects}");
        assert_eq!(effects["available"], verdict == "eligible", "{effects}");
        let current = combat(&table.dm).await;
        let request = json!({"protocolVersion":1,"commandId":Uuid::new_v4(),
            "expectedMembershipEpoch":current["membershipEpoch"],"expectedSessionId":current["sessionId"],
            "expectedRevision":current["active"]["revision"],"castRevision":row["intentRevision"],
            "encounterId":current["active"]["id"],"participantId":if verdict=="invalid" {&invalid["id"]} else {&eligible["id"]}});
        let (status, result) = table
            .request(&table.dm, Method::POST, &path, Some(&request))
            .await;
        assert_eq!(
            status,
            if verdict == "eligible" { 200 } else { 409 },
            "{result}"
        );
        ids.push(intent);
        for _ in 0..3 {
            command("nextTurn", json!({})).await;
        }
    }
    let (_, records) = table
        .request(&table.player, Method::GET, &caster.path, None)
        .await;
    for intent in ids {
        let row = records["casts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == intent)
            .unwrap();
        assert!(row.get("targetDisposition").is_none());
    }
    let player_view = combat(&table.player).await;
    assert!(
        player_view["active"]["participants"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row.get("creatureType").is_none())
    );
    command("visibility",json!({"participantId":invalid["id"],"visibility":{"initiative":true,"identity":true,"creatureType":true}})).await;
    let visible = combat(&table.player).await;
    assert!(
        visible["active"]["participants"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["creatureType"] == "beast")
    );
    let (_, publicly_invalid) = caster
        .preview(&table.player, &choice(&invalid["presentationId"], false))
        .await;
    assert_eq!(publicly_invalid["ready"], false, "{publicly_invalid}");
    assert!(
        publicly_invalid["missing"]
            .as_array()
            .unwrap()
            .iter()
            .any(|text| text == "La creatura non soddisfa i requisiti della fonte.")
    );
}
