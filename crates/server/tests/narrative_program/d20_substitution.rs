use super::*;

const FEATURE: &str = "feature.pending-d20.recorded-signs";
const UPGRADE: &str = "feature.pending-d20.additional-sign";
const FOCUS: &str = "spell.pending-d20.held-focus";
const EFFECT: &str = "effect.pending-d20.muted-ears";

fn reference(id: &str) -> Value {
    json!({"entryId":id,"packId":"demo.pending-d20","packVersion":"1.0.0","revision":1})
}

async fn checked(
    f: &Fixture,
    actor: &Member,
    method: Method,
    path: &str,
    input: Option<Value>,
    expected: StatusCode,
) -> Value {
    let response = call(&f.app, actor, method, path, input).await;
    let status = response.status();
    let result = body(response).await;
    assert_eq!(status, expected, "{path}: {result}");
    result
}

async fn envelope(f: &Fixture, actor: &Member, mut fields: Value) -> Value {
    fields["protocolVersion"] = json!(1);
    fields["commandId"] = json!(Uuid::new_v4());
    fields["expectedMembershipEpoch"] = f.program(actor).await["membershipEpoch"].clone();
    fields
}

async fn roll(f: &Fixture, roller: Uuid, mode: &str) -> String {
    let encounter = combat::snapshot(f, &f.dm).await;
    let target = encounter["active"]["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == "Bersaglio occulto")
        .unwrap();
    let input = envelope(f, &f.dm, json!({
        "kind":"attack","label":"Tiro fisico","mode":mode,"recipients":[roller],"adjustment":5,
        "attackContext":{"target":{"kind":"creature","encounterId":encounter["active"]["id"],"participantId":target["id"]}}
    })).await;
    let issued = checked(
        f,
        &f.dm,
        Method::POST,
        &format!("{}/narrative/rolls", f.base),
        Some(input),
        StatusCode::OK,
    )
    .await;
    format!(
        "{}/narrative/rolls/{}",
        f.base,
        issued["id"].as_str().unwrap()
    )
}

async fn record(f: &Fixture, holder: &Member, count: usize, dice: Vec<u8>) {
    let roster = format!("{}/rests", f.base);
    let list = checked(f, &f.dm, Method::GET, &roster, None, StatusCode::OK).await;
    let character = holder.character.unwrap();
    let participant = list["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["characterId"] == json!(character))
        .unwrap();
    let input = envelope(
        f,
        &f.dm,
        json!({"expectedSessionId":list["sessionId"],"kind":"long","requirementsConfirmed":true,
        "participants":[{"characterId":character,"expectedRevision":participant["revision"]}]}),
    )
    .await;
    let rest = checked(f, &f.dm, Method::POST, &roster, Some(input), StatusCode::OK).await;
    let character_path = format!("{}/characters/{character}/rests", f.base);
    let view = checked(
        f,
        holder,
        Method::GET,
        &character_path,
        None,
        StatusCode::OK,
    )
    .await;
    let pending = view["pending"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["restId"] == rest["restId"])
        .unwrap();
    let choice = pending["choices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["choice"]["kind"] == "recordD20Substitution")
        .unwrap();
    assert_eq!(choice["choice"]["count"], count);
    let path = format!(
        "{character_path}/{}/choices",
        rest["restId"].as_str().unwrap()
    );
    assert_eq!(choice["choice"]["source"], reference(FEATURE));
    let invalid = envelope(
        f,
        holder,
        json!({"expectedSessionId":view["sessionId"],"expectedRevision":view["revision"],
        "choiceId":choice["id"],"resolution":{"kind":"recordD20Substitution","results":[21]}}),
    )
    .await;
    checked(
        f,
        holder,
        Method::POST,
        &path,
        Some(invalid),
        StatusCode::BAD_REQUEST,
    )
    .await;
    let input = envelope(
        f,
        holder,
        json!({"expectedSessionId":view["sessionId"],"expectedRevision":view["revision"],
        "choiceId":choice["id"],"resolution":{"kind":"recordD20Substitution","results":dice}}),
    )
    .await;
    let saved = checked(
        f,
        holder,
        Method::POST,
        &path,
        Some(input.clone()),
        StatusCode::OK,
    )
    .await;
    assert_eq!(
        checked(f, holder, Method::POST, &path, Some(input), StatusCode::OK).await,
        saved
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn one_recorded_d20_replaces_one_pending_roll_per_turn_without_exposing_its_source(
    db: PgPool,
) {
    let f = Fixture::new(&db).await;
    let dm = &f.dm;
    let [holder, roller, visitor] = &f.players;
    let holder_id = holder.character.unwrap();
    let roller_id = roller.character.unwrap();
    sqlx::query("UPDATE grimoria.accounts SET role='owner' WHERE id=$1")
        .bind(dm.id)
        .execute(&db)
        .await
        .unwrap();
    let mut pack: Value = serde_json::from_str(include_str!(
        "../../../../contracts/rules/fixtures/d20-substitution.json"
    ))
    .unwrap();
    pack["entries"].as_array_mut().unwrap().push(json!({
        "id":FOCUS,"kind":"spell","source":"pending-d20","revision":1,"visibility":"public",
        "translations":{"en":{"name":"Held Focus","description":"Synthetic concentration fixture."}},
        "data":{"level":1,"castingTime":{"amount":1,"unit":"action"},"range":{"kind":"self"},
                "components":{"verbal":true},"duration":{"kind":"timed","amount":1,"unit":"minute","endsOn":["elapsed","concentration-lost"]},"concentration":true},"relations":[]
    }));
    pack["entries"].as_array_mut().unwrap().push(json!({
        "id":EFFECT,"kind":"effect","source":"pending-d20","revision":1,"visibility":"public",
        "translations":{"en":{"name":"Muted Ears","description":"Synthetic repeated saving throw fixture."}},
        "data":{"effectLifecycle":{"version":1,"condition":{"kind":"deafened","edition":"2024"},
            "endOnSave":{"ability":"wis","when":"endOfTargetTurn"}}},"relations":[]
    }));
    let installed = checked(
        &f,
        dm,
        Method::POST,
        "/api/v1/admin/catalog/install",
        Some(pack),
        StatusCode::OK,
    )
    .await;
    let release: Uuid = serde_json::from_value(installed["releaseId"].clone()).unwrap();
    checked(
        &f,
        dm,
        Method::PUT,
        &format!("{}/catalog/lock", f.base),
        Some(json!({"ruleset":"2024","releaseIds":[release],"expectedReleaseIds":[]})),
        StatusCode::OK,
    )
    .await;
    let grant = |id| json!({"benefit":{"kind":"entry","entry":reference(id)}});
    for (member, reports) in [
        (holder, json!({"grants":[grant(FEATURE)]})),
        (roller, json!({})),
    ] {
        sqlx::query("INSERT INTO grimoria.character_sheets(character_id,campaign_id,account_id,mode,build,state,evaluation)
            VALUES($1,$2,$3,'transcription','{}',$4,$5)")
            .bind(member.character).bind(f.campaign).bind(member.id)
            .bind(json!({"level":3,"hitPoints":{"current":18,"maximum":18,"temporary":0},
                "proficiencyRanksLevel":3,"proficiencyRanks":{"saving-throw.con":"none","saving-throw.wis":"none"},
                "abilityScores":{"strength":10,"dexterity":10,"constitution":14,"intelligence":10,"wisdom":10,"charisma":10}}))
            .bind(reports).execute(&db).await.unwrap();
    }
    for id in [FEATURE, UPGRADE] {
        sqlx::query(
            "INSERT INTO grimoria.catalog_references
            (id,campaign_id,account_id,character_id,consumer,release_id,entry_id,revision)
            VALUES($1,$2,$3,$4,'builder',$5,$6,1)",
        )
        .bind(Uuid::new_v4())
        .bind(f.campaign)
        .bind(holder.id)
        .bind(holder_id)
        .bind(release)
        .bind(id)
        .execute(&db)
        .await
        .unwrap();
    }
    checked(
        &f,
        dm,
        Method::POST,
        &format!("{}/sessions", f.base),
        Some(json!({})),
        StatusCode::OK,
    )
    .await;
    record(&f, holder, 2, vec![1, 6]).await;
    let runtime = format!("{}/characters/{holder_id}/runtime", f.base);
    let base = checked(&f, holder, Method::GET, &runtime, None, StatusCode::OK).await;
    assert_eq!(base["d20Substitutions"][0]["results"], json!([1, 6]));
    sqlx::query("UPDATE grimoria.character_sheets SET evaluation=$2 WHERE character_id=$1")
        .bind(holder_id)
        .bind(json!({"grants":[grant(FEATURE),grant(UPGRADE)]}))
        .execute(&db)
        .await
        .unwrap();
    record(&f, holder, 3, vec![7, 7, 20]).await;

    combat::apply(&f,dm,"startEncounter",json!({
        "title":"Rovina","mode":"hidden","characters":[holder_id,roller_id],
        "creatures":[{"name":"Bersaglio occulto","kind":"enemy","maxHp":17,"armorClass":12,"quantity":1}]
    })).await;
    let snap = combat::snapshot(&f, dm).await;
    for (index, row) in snap["active"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
    {
        combat::apply(
            &f,
            dm,
            "initiative",
            json!({"rowId":row["id"],"total":18-index}),
        )
        .await;
    }
    combat::apply(&f, dm, "startTurns", json!({})).await;
    let route = roll(&f, roller_id, "normal").await;
    let target = format!("{route}/{roller_id}");
    let options = format!("{target}/d20-substitutions");
    checked(
        &f,
        roller,
        Method::GET,
        &options,
        None,
        StatusCode::FORBIDDEN,
    )
    .await;
    let offered = checked(&f, dm, Method::GET, &options, None, StatusCode::OK).await;
    let candidate = &offered["candidates"][0];
    assert_eq!(candidate["pool"]["results"], json!([7, 7, 20]));
    let selection = |offered: &Value, index| {
        let c = &offered["candidates"][0];
        json!({"characterId":holder_id,"source":c["pool"]["source"],"poolIndex":index,
            "expectedSourceRevision":c["revision"],"expectedSessionId":offered["sessionId"],
            "expectedTurn":c["turn"],"holderChose":true,"beforeRoll":true,"seesRoller":true})
    };
    let choice = |substitution| json!({"action":"substituteD20","expectedRevision":1,"substitution":substitution});
    let valid = envelope(&f, dm, choice(selection(&offered, 2))).await;
    for field in ["holderChose", "beforeRoll", "seesRoller"] {
        let mut bad = selection(&offered, 2);
        bad[field] = json!(false);
        let invalid = envelope(&f, dm, choice(bad)).await;
        checked(
            &f,
            dm,
            Method::PUT,
            &target,
            Some(invalid),
            StatusCode::BAD_REQUEST,
        )
        .await;
    }
    let forge = envelope(&f, roller, choice(selection(&offered, 2))).await;
    checked(
        &f,
        roller,
        Method::PUT,
        &target,
        Some(forge),
        StatusCode::FORBIDDEN,
    )
    .await;
    let response = checked(
        &f,
        dm,
        Method::PUT,
        &target,
        Some(valid.clone()),
        StatusCode::OK,
    )
    .await;
    assert_eq!(
        checked(
            &f,
            dm,
            Method::PUT,
            &target,
            Some(valid.clone()),
            StatusCode::OK
        )
        .await,
        response
    );
    let own = checked(&f, roller, Method::GET, &route, None, StatusCode::OK).await;
    assert_eq!(own["recipients"][0]["substitutedD20"], 20);
    assert_eq!(own["recipients"][0]["total"], 25);
    for secret in [
        holder_id.to_string(),
        FEATURE.into(),
        "Bersaglio occulto".into(),
    ] {
        assert!(!own.to_string().contains(&secret));
    }
    checked(
        &f,
        visitor,
        Method::GET,
        &route,
        None,
        StatusCode::NOT_FOUND,
    )
    .await;
    let natural_effect = |hit| json!({"action":"resolveAttack","expectedRevision":response["revision"],"attackHit":hit});
    let miss = envelope(&f, dm, natural_effect(false)).await;
    checked(
        &f,
        dm,
        Method::PUT,
        &target,
        Some(miss),
        StatusCode::BAD_REQUEST,
    )
    .await;
    let hit = envelope(&f, dm, natural_effect(true)).await;
    let resolved = checked(&f, dm, Method::PUT, &target, Some(hit), StatusCode::OK).await;
    assert_eq!(resolved["attackOutcome"], "critical");
    let late = envelope(&f, dm, choice(selection(&offered, 1))).await;
    checked(
        &f,
        dm,
        Method::PUT,
        &target,
        Some(late),
        StatusCode::CONFLICT,
    )
    .await;

    let second = roll(&f, roller_id, "normal").await;
    let second = format!("{second}/{roller_id}");
    let second_options = format!("{second}/d20-substitutions");
    let same = checked(&f, dm, Method::GET, &second_options, None, StatusCode::OK).await;
    assert_eq!(same["candidates"], json!([]));
    let balance = checked(&f, holder, Method::GET, &runtime, None, StatusCode::OK).await;
    assert_eq!(balance["d20Substitutions"][0]["results"], json!([7, 7]));
    let mut same_turn = selection(&offered, 0);
    same_turn["expectedSourceRevision"] = balance["revision"].clone();
    let denied = envelope(&f, dm, choice(same_turn.clone())).await;
    checked(
        &f,
        dm,
        Method::PUT,
        &second,
        Some(denied),
        StatusCode::CONFLICT,
    )
    .await;
    combat::apply(&f, dm, "nextTurn", json!({})).await;
    let obsolete = envelope(&f, dm, choice(same_turn)).await;
    checked(
        &f,
        dm,
        Method::PUT,
        &second,
        Some(obsolete),
        StatusCode::CONFLICT,
    )
    .await;
    assert_eq!(
        checked(&f, dm, Method::PUT, &target, Some(valid), StatusCode::OK).await,
        response
    );

    let advantage = roll(&f, roller_id, "advantage").await;
    let advantage_target = format!("{advantage}/{roller_id}");
    let refused = checked(
        &f,
        dm,
        Method::GET,
        &format!("{advantage_target}/d20-substitutions"),
        None,
        StatusCode::OK,
    )
    .await;
    assert_eq!(refused["candidates"], json!([]));
    assert!(
        refused["unavailableReason"]
            .as_str()
            .unwrap()
            .contains("svantaggio")
    );
    let next = checked(&f, dm, Method::GET, &second_options, None, StatusCode::OK).await;
    let invalid = envelope(&f, dm, choice(selection(&next, 0))).await;
    checked(
        &f,
        dm,
        Method::PUT,
        &advantage_target,
        Some(invalid),
        StatusCode::CONFLICT,
    )
    .await;
    let first = envelope(&f, dm, choice(selection(&next, 0))).await;
    let competing = envelope(&f, dm, choice(selection(&next, 1))).await;
    let (a, b) = tokio::join!(
        call(&f.app, dm, Method::PUT, &second, Some(first)),
        call(&f.app, dm, Method::PUT, &second, Some(competing)),
    );
    let mut statuses = [a.status(), b.status()];
    statuses.sort();
    assert_eq!(statuses, [StatusCode::OK, StatusCode::CONFLICT]);
    let balance = checked(&f, holder, Method::GET, &runtime, None, StatusCode::OK).await;
    assert_eq!(balance["d20Substitutions"][0]["results"], json!([7]));

    combat::apply(&f, dm, "nextTurn", json!({})).await;
    let concentration_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO grimoria.character_concentrations
        (campaign_id,character_id,id,release_id,entry_id,source_revision,edition)
        VALUES($1,$2,$3,$4,$5,1,'2024')",
    )
    .bind(f.campaign)
    .bind(roller_id)
    .bind(concentration_id)
    .bind(release)
    .bind(FOCUS)
    .execute(&db)
    .await
    .unwrap();
    let effects = format!("{}/characters/{roller_id}/effects", f.base);
    let view = checked(&f, dm, Method::GET, &effects, None, StatusCode::OK).await;
    let request = envelope(
        &f,
        dm,
        json!({"expectedRevision":view["revision"],"expectedSessionId":view["sessionId"],
        "operation":{"kind":"requestConcentrationCheck","concentrationId":concentration_id,"dc":15,
        "circumstance":"Prova ambientale privata"}}),
    )
    .await;
    checked(
        &f,
        dm,
        Method::POST,
        &effects,
        Some(request),
        StatusCode::OK,
    )
    .await;
    let pending = checked(
        &f,
        dm,
        Method::GET,
        &format!("{}/narrative/rolls?pending=true", f.base),
        None,
        StatusCode::OK,
    )
    .await;
    let roll = pending["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["reason"] == "concentration")
        .unwrap();
    let path = format!(
        "{}/narrative/rolls/{}",
        f.base,
        roll["id"].as_str().unwrap()
    );
    let focus_path = format!("{path}/{roller_id}");
    let available = checked(
        &f,
        dm,
        Method::GET,
        &format!("{focus_path}/d20-substitutions"),
        None,
        StatusCode::OK,
    )
    .await;
    assert_eq!(
        available["candidates"][0]["pool"]["results"],
        json!([7]),
        "{available}"
    );
    let selected = envelope(&f, dm, choice(selection(&available, 0))).await;
    let focus_receipt = checked(
        &f,
        dm,
        Method::PUT,
        &focus_path,
        Some(selected),
        StatusCode::OK,
    )
    .await;
    let focus_roll = checked(&f, roller, Method::GET, &path, None, StatusCode::OK).await;
    assert_eq!(focus_roll["recipients"][0]["total"], 9);
    assert!(focus_roll.get("dc").is_none());
    if focus_roll["recipients"][0]["concentrationActive"] == true {
        let correct = envelope(
            &f,
            dm,
            json!({"action":"correct","expectedRevision":focus_receipt["revision"],
            "total":9,"concentrationOutcome":"lost"}),
        )
        .await;
        checked(
            &f,
            dm,
            Method::PUT,
            &focus_path,
            Some(correct),
            StatusCode::OK,
        )
        .await;
    }
    let loss: bool = sqlx::query_scalar(
        "SELECT ended_at IS NOT NULL FROM grimoria.character_concentrations WHERE id=$1",
    )
    .bind(concentration_id)
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(loss);
    combat::apply(&f, dm, "conclude", json!({})).await;
    record(&f, holder, 3, vec![3, 4, 5]).await;
    let refreshed = checked(&f, holder, Method::GET, &runtime, None, StatusCode::OK).await;
    assert_eq!(
        refreshed["d20Substitutions"][0]["results"],
        json!([3, 4, 5])
    );

    let view = checked(&f, dm, Method::GET, &effects, None, StatusCode::OK).await;
    let apply = envelope(
        &f,
        dm,
        json!({"expectedRevision":view["revision"],"expectedSessionId":view["sessionId"],
        "operation":{"kind":"apply","effect":{"name":"Muted Ears","description":"Synthetic",
        "reference":reference(EFFECT),"concentration":false,"modifiers":[]}}}),
    )
    .await;
    checked(&f, dm, Method::POST, &effects, Some(apply), StatusCode::OK).await;
    let target_view = checked(&f, dm, Method::GET, &effects, None, StatusCode::OK).await;
    let effect = target_view["effects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["reference"] == reference(EFFECT))
        .unwrap();
    let attempt = envelope(
        &f,
        dm,
        json!({"kind":"save","stat":"wis","mode":"normal","dc":3,
        "recipients":[roller_id],"label":"Tiro salvezza dell’effetto","endEffectId":effect["id"],
        "expectedSessionId":target_view["sessionId"]}),
    )
    .await;
    let linked = checked(
        &f,
        dm,
        Method::POST,
        &format!("{}/narrative/rolls", f.base),
        Some(attempt),
        StatusCode::OK,
    )
    .await;
    let link = format!(
        "{}/narrative/rolls/{}/{roller_id}",
        f.base,
        linked["id"].as_str().unwrap()
    );
    let link_options = format!("{link}/d20-substitutions");
    let free = checked(&f, dm, Method::GET, &link_options, None, StatusCode::OK).await;
    assert_eq!(free["candidates"], json!([]));
    assert_eq!(free["tableTurn"]["boundary"], Value::Null);
    let advance = format!("{}/narrative/rolls/table-turn", f.base);
    let attest = |confirmed| json!({"expectedSessionId":free["sessionId"],"previous":null,"turnConfirmed":confirmed});
    let denied = envelope(&f, holder, attest(true)).await;
    checked(
        &f,
        holder,
        Method::POST,
        &advance,
        Some(denied),
        StatusCode::FORBIDDEN,
    )
    .await;
    let missing = envelope(&f, dm, attest(false)).await;
    checked(
        &f,
        dm,
        Method::POST,
        &advance,
        Some(missing),
        StatusCode::BAD_REQUEST,
    )
    .await;
    let accepted = envelope(&f, dm, attest(true)).await;
    let turn = checked(
        &f,
        dm,
        Method::POST,
        &advance,
        Some(accepted.clone()),
        StatusCode::OK,
    )
    .await;
    assert_eq!(
        checked(
            &f,
            dm,
            Method::POST,
            &advance,
            Some(accepted),
            StatusCode::OK
        )
        .await,
        turn
    );
    let stale = envelope(&f, dm, attest(true)).await;
    checked(
        &f,
        dm,
        Method::POST,
        &advance,
        Some(stale),
        StatusCode::CONFLICT,
    )
    .await;
    let offered = checked(&f, dm, Method::GET, &link_options, None, StatusCode::OK).await;
    assert_eq!(offered["tableTurn"], turn);
    let select = envelope(&f, dm, choice(selection(&offered, 0))).await;
    let proposed = checked(&f, dm, Method::PUT, &link, Some(select), StatusCode::OK).await;
    let end = envelope(
        &f,
        dm,
        json!({"action":"resolveEffectSave","expectedRevision":proposed["revision"]}),
    )
    .await;
    let resolved = checked(&f, dm, Method::PUT, &link, Some(end), StatusCode::OK).await;
    assert_eq!(resolved["effectSaveOutcome"], "ended");
    let after = checked(&f, holder, Method::GET, &runtime, None, StatusCode::OK).await;
    assert_eq!(after["d20Substitutions"][0]["results"], json!([4, 5]));
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn an_upgrade_resolves_its_own_release_when_two_pinned_pools_share_an_entry_id(db: PgPool) {
    let f = Fixture::new(&db).await;
    let dm = &f.dm;
    let owner = &f.players[0];
    let character = owner.character.unwrap();
    sqlx::query("UPDATE grimoria.accounts SET role='owner' WHERE id=$1")
        .bind(dm.id)
        .execute(&db)
        .await
        .unwrap();
    let mut pack: Value = serde_json::from_str(include_str!(
        "../../../../contracts/rules/fixtures/d20-substitution.json"
    ))
    .unwrap();
    let first = checked(
        &f,
        dm,
        Method::POST,
        "/api/v1/admin/catalog/install",
        Some(pack.clone()),
        StatusCode::OK,
    )
    .await;
    pack["manifest"]["version"] = json!("1.1.0");
    let later = checked(
        &f,
        dm,
        Method::POST,
        "/api/v1/admin/catalog/install",
        Some(pack),
        StatusCode::OK,
    )
    .await;
    let old: Uuid = serde_json::from_value(first["releaseId"].clone()).unwrap();
    let new: Uuid = serde_json::from_value(later["releaseId"].clone()).unwrap();
    checked(
        &f,
        dm,
        Method::PUT,
        &format!("{}/catalog/lock", f.base),
        Some(json!({"ruleset":"2024","releaseIds":[new],"expectedReleaseIds":[]})),
        StatusCode::OK,
    )
    .await;
    let exact = |edition, id| json!({"entryId":id,"packId":"demo.pending-d20","packVersion":edition,"revision":1});
    let (version, release) = if old > new {
        ("1.0.0", old)
    } else {
        ("1.1.0", new)
    };
    let granted = [
        exact("1.0.0", FEATURE),
        exact("1.1.0", FEATURE),
        exact(version, UPGRADE),
    ]
    .map(|entry| json!({"benefit":{"kind":"entry","entry":entry}}));
    sqlx::query("INSERT INTO grimoria.character_sheets(character_id,campaign_id,account_id,mode,build,state,evaluation)
        VALUES($1,$2,$3,'transcription','{}',$4,$5)")
        .bind(character).bind(f.campaign).bind(owner.id)
        .bind(json!({"level":3,"hitPoints":{"current":18,"maximum":18,"temporary":0}}))
        .bind(json!({"grants":granted})).execute(&db).await.unwrap();
    for (release, id) in [(old, FEATURE), (new, FEATURE), (release, UPGRADE)] {
        sqlx::query(
            "INSERT INTO grimoria.catalog_references
            (id,campaign_id,account_id,character_id,consumer,release_id,entry_id,revision)
            VALUES($1,$2,$3,$4,'builder',$5,$6,1)",
        )
        .bind(Uuid::new_v4())
        .bind(f.campaign)
        .bind(owner.id)
        .bind(character)
        .bind(release)
        .bind(id)
        .execute(&db)
        .await
        .unwrap();
    }
    let path = format!("{}/characters/{character}/rests", f.base);
    let options = checked(&f, owner, Method::GET, &path, None, StatusCode::OK).await;
    let plans: std::collections::BTreeMap<_, _> = options["long"]["choices"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|choice| choice["kind"] == "recordD20Substitution")
        .map(|choice| {
            (
                choice["source"]["packVersion"].as_str().unwrap(),
                choice["count"].as_i64().unwrap(),
            )
        })
        .collect();
    assert_eq!(plans.len(), 2);
    assert_eq!(plans[version], 3);
    assert!(
        plans
            .iter()
            .any(|(other, count)| *other != version && *count == 2)
    );
}
