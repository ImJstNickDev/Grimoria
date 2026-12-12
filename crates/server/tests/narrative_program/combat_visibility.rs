use super::combat::{apply, command, send, snapshot};
use super::*;

async fn player_invalidations(db: &PgPool, f: &Fixture, actor: &Member) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM grimoria.outbox_events WHERE campaign_id=$1 AND (recipient_id=$2 OR recipient_id IS NULL) AND kind LIKE 'combat.%'")
        .bind(f.campaign).bind(actor.id).fetch_one(db).await.unwrap()
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn private_transitions_and_familiar_control_follow_the_enrolled_character(db: PgPool) {
    let f = Fixture::new(&db).await;
    assert!(
        call(
            &f.app,
            &f.dm,
            Method::POST,
            &format!("{}/sessions", f.base),
            Some(json!({}))
        )
        .await
        .status()
        .is_success()
    );
    let owner = &f.players[0];
    let other = &f.players[1];
    let excluded = &f.players[2];
    let id = owner.character.unwrap();
    let seeds = json!([
        {"name":"Corvo", "quantity":1,"kind":"familiar","maxHp":4,"speedFeet":30,"controller":id,"sharedTurn":true},
        {"name":"Gufo", "quantity":1,"kind":"familiar","maxHp":5,"speedFeet":30,"controller":id},
        {"name":"Primo segreto","quantity":1,"kind":"enemy","maxHp":9},
        {"name":"Secondo segreto","quantity":1,"kind":"enemy","maxHp":9}
    ]);
    apply(&f,&f.dm,"startEncounter",json!({"title":"Privato","mode":"hidden","creatures":seeds,"characters":[id,other.character]})).await;
    let initial = snapshot(&f, &f.dm).await;
    let encounter = &initial["active"];
    let rows = encounter["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 5);
    for row in rows {
        let total = match row["name"].as_str().unwrap() {
            "Primo segreto" => 25,
            "Secondo segreto" => 22,
            "Gufo" => 19,
            "Viandante 0" => 16,
            _ => 12,
        };
        apply(
            &f,
            &f.dm,
            "initiative",
            json!({"rowId":row["id"],"total":total}),
        )
        .await;
    }
    apply(&f, &f.dm, "startTurns", json!({})).await;
    let before = snapshot(&f, owner).await;
    let count = player_invalidations(&db, &f, owner).await;
    apply(&f, &f.dm, "nextTurn", json!({})).await;
    assert_eq!(before, snapshot(&f, owner).await);
    assert_eq!(count, player_invalidations(&db, &f, owner).await);
    assert_eq!(player_invalidations(&db, &f, excluded).await, 0);
    for suffix in ["", "/history"] {
        let path = format!(
            "{}/combat/{}{}",
            f.base,
            encounter["id"].as_str().unwrap(),
            suffix
        );
        assert_eq!(
            call(&f.app, owner, Method::GET, &path, None).await.status(),
            StatusCode::NOT_FOUND
        );
    }
    apply(&f, &f.dm, "nextTurn", json!({})).await;
    let owner_view = snapshot(&f, owner).await;
    let own = owner_view["active"]["participants"].as_array().unwrap();
    let owl = own.iter().find(|p| p["name"] == "Gufo").unwrap();
    let raven = own.iter().find(|p| p["name"] == "Corvo").unwrap();
    assert_eq!(owner_view["active"]["currentRow"], owl["rowId"]);
    assert_ne!(owl["rowId"], raven["rowId"]);
    assert_eq!(
        raven["rowId"],
        own.iter()
            .find(|p| p["characterId"] == id.to_string())
            .unwrap()["rowId"]
    );
    let mut spend = command(
        &owner_view,
        "economy",
        json!({"participantId":owl["id"],"poolId":"movement","operation":"spend","amount":5,"confirm":true}),
    );
    spend["expectedRevision"] = owl["economy"]["revision"].clone();
    assert_eq!(send(&f, owner, &spend).await.status(), StatusCode::OK);
    let other_view = snapshot(&f, other).await;
    assert!(!other_view.to_string().contains("Gufo"));
    let probe = command(&other_view, "economy", spend["payload"].clone());
    assert_eq!(
        send(&f, other, &probe).await.status(),
        StatusCode::NOT_FOUND
    );
    let switched = f.character(&db, owner, "Un altro personaggio").await;
    assert_ne!(switched, id);
    assert!(snapshot(&f, owner).await["active"].is_null());
    assert_eq!(
        send(&f, owner, &spend).await.status(),
        StatusCode::NOT_FOUND
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn homebrew_condition_defenses_resolve_imported_effects_and_keep_role_evidence_private(
    db: PgPool,
) {
    const EFFECT: &str = "effect.stained-glass.saffron-veil";
    const ROLE: &str = "crystal-custodian";
    let f = Fixture::new(&db).await;
    let player = &f.players[0];
    sqlx::query("UPDATE grimoria.accounts SET role='owner' WHERE id=$1")
        .bind(f.dm.id)
        .execute(&db)
        .await
        .unwrap();
    let pack: Value = serde_json::from_str(include_str!(
        "../../../../contracts/compendium/domains/condition-defenses.fixture.json"
    ))
    .unwrap();
    let mut broken = pack.clone();
    broken["entries"].as_array_mut().unwrap().remove(1);
    let missing = call(
        &f.app,
        &f.dm,
        Method::POST,
        "/api/v1/admin/catalog/install",
        Some(broken),
    )
    .await;
    assert_eq!(missing.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body(missing).await["errors"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| {
                entry["code"] == "unresolved_reference"
                    && entry["path"]
                        == "/entries/0/data/statBlock/defenses/immunities/0/predicate/effect/target"
            })
    );
    let installed = call(
        &f.app,
        &f.dm,
        Method::POST,
        "/api/v1/admin/catalog/install",
        Some(pack),
    )
    .await;
    let status = installed.status();
    let installed = body(installed).await;
    assert_eq!(status, StatusCode::OK, "{installed}");
    let release: Uuid = serde_json::from_value(installed["releaseId"].clone()).unwrap();
    assert_eq!(
        call(
            &f.app,
            &f.dm,
            Method::PUT,
            &format!("{}/catalog/lock", f.base),
            Some(json!({"ruleset":"2024","releaseIds":[release],"expectedReleaseIds":[]})),
        )
        .await
        .status(),
        StatusCode::OK
    );
    assert!(
        call(
            &f.app,
            &f.dm,
            Method::POST,
            &format!("{}/sessions", f.base),
            Some(json!({}))
        )
        .await
        .status()
        .is_success()
    );
    apply(&f, &f.dm, "startEncounter", json!({
        "title":"Vetrata","mode":"public","characters":[player.character],"creatures":[
            {"name":"Prisma","quantity":1,"kind":"familiar","visibility":{"initiative":true,"conditions":true},
             "reference":{"entryId":"creature.stained-glass.prism-keeper","releaseId":release,"revision":1}},
            {"name":"Custode segreto","quantity":1,"kind":"enemy","maxHp":12},
            {"name":"Estraneo segreto","quantity":1,"kind":"enemy","maxHp":12}
        ]
    })).await;
    let dm_view = snapshot(&f, &f.dm).await;
    let id = |name| -> Uuid {
        let participant = dm_view["active"]["participants"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["name"] == name)
            .unwrap();
        serde_json::from_value(participant["id"].clone()).unwrap()
    };
    let prism = id("Prisma");
    let custodian = id("Custode segreto");
    let stranger = id("Estraneo segreto");
    let encounter: Uuid = serde_json::from_value(dm_view["active"]["id"].clone()).unwrap();
    let mut payload = json!({"participantId":prism,"operation":"apply",
        "effect":{"condition":"poisoned","name":"Avvelenato"}});
    let unknown = send(&f, &f.dm, &command(&dm_view, "condition", payload.clone())).await;
    assert_eq!(unknown.status(), StatusCode::CONFLICT);
    assert_eq!(
        body(unknown).await["error"]["code"],
        "manual_condition_required"
    );
    payload["defenseAttestation"] = json!({"kind":"roleSource","role":"unrelated-role",
        "roleParticipantId":custodian,"effectSourceId":stranger});
    payload["reason"] = json!("Origine verificata al tavolo");
    assert_eq!(
        send(&f, &f.dm, &command(&dm_view, "condition", payload.clone()))
            .await
            .status(),
        StatusCode::BAD_REQUEST
    );
    payload["defenseAttestation"]["role"] = json!(ROLE);
    let mut invalid_role = payload.clone();
    invalid_role["defenseAttestation"]["roleParticipantId"] = json!(prism);
    assert_eq!(
        send(&f, &f.dm, &command(&dm_view, "condition", invalid_role))
            .await
            .status(),
        StatusCode::BAD_REQUEST
    );
    let player_view = snapshot(&f, player).await;
    assert_eq!(
        send(
            &f,
            player,
            &command(&player_view, "condition", payload.clone())
        )
        .await
        .status(),
        StatusCode::FORBIDDEN
    );
    let immune = send(&f, &f.dm, &command(&dm_view, "condition", payload.clone())).await;
    assert_eq!(immune.status(), StatusCode::CONFLICT);
    assert_eq!(body(immune).await["error"]["code"], "conflict");
    payload["defenseAttestation"]["effectSourceId"] = json!(custodian);
    payload["effect"] = json!({"condition":"frightened","name":"Spaventato"});
    let absolute = send(&f, &f.dm, &command(&dm_view, "condition", payload.clone())).await;
    assert_eq!(absolute.status(), StatusCode::CONFLICT);
    assert_eq!(body(absolute).await["error"]["code"], "conflict");
    payload["effect"] = json!({"condition":"poisoned","name":"Avvelenato"});
    apply(&f, &f.dm, "condition", payload.clone()).await;
    let history_path = format!("{}/combat/{encounter}/history", f.base);
    let history = body(call(&f.app, &f.dm, Method::GET, &history_path, None).await).await;
    assert!(history["items"].as_array().unwrap().iter().any(|row| {
        row["detail"]["defenseAttestation"] == payload["defenseAttestation"]
            && row["detail"]["reason"] == payload["reason"]
    }));
    assert_eq!(
        call(&f.app, player, Method::GET, &history_path, None)
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
    let projected = snapshot(&f, player).await.to_string();
    for private in [
        prism.to_string(),
        custodian.to_string(),
        stranger.to_string(),
        ROLE.into(),
        "Origine verificata al tavolo".into(),
        "defenseAttestation".into(),
    ] {
        assert!(
            !projected.contains(&private),
            "received private field {private}"
        );
    }

    let mut override_payload = json!({"participantId":prism,"operation":"apply",
        "effect":{"condition":"frightened","name":"Spaventato"},"overrideImmunity":true});
    let dm_view = snapshot(&f, &f.dm).await;
    assert_eq!(
        send(
            &f,
            &f.dm,
            &command(&dm_view, "condition", override_payload.clone())
        )
        .await
        .status(),
        StatusCode::BAD_REQUEST
    );
    override_payload["reason"] = json!("Deroga concordata al tavolo");
    apply(&f, &f.dm, "condition", override_payload).await;

    let charm = json!({"participantId":prism,"operation":"apply",
        "effect":{"condition":"charmed","name":"Affascinato"}});
    let dm_view = snapshot(&f, &f.dm).await;
    let unknown = send(&f, &f.dm, &command(&dm_view, "condition", charm.clone())).await;
    assert_eq!(unknown.status(), StatusCode::CONFLICT);
    assert_eq!(
        body(unknown).await["error"]["code"],
        "manual_condition_required"
    );
    // Seed a serialized operational record to isolate exact binding and suppression from spell casting.
    let mut active = json!([{"id":Uuid::new_v4(),"name":"Velo di zafferano","operational":true,
        "sourceReleaseId":release,"reference":{"entryId":EFFECT,"packId":"homebrew.stained-glass",
        "packVersion":"1.0.0","revision":1}}]);
    async fn seed_effects(
        db: &PgPool,
        campaign: Uuid,
        encounter: Uuid,
        target: Uuid,
        effects: &Value,
    ) {
        sqlx::query(
            "UPDATE grimoria.combat_encounters SET state=jsonb_set(state,'{participants}',(
            SELECT jsonb_agg(CASE WHEN entry->>'id'=$3::uuid::text
                THEN jsonb_set(entry,'{ruleEffects}',$4::jsonb) ELSE entry END ORDER BY pos)
            FROM jsonb_array_elements(state->'participants') WITH ORDINALITY AS member(entry,pos)))
            WHERE campaign_id=$1 AND id=$2",
        )
        .bind(campaign)
        .bind(encounter)
        .bind(target)
        .bind(effects)
        .execute(db)
        .await
        .unwrap();
    }
    seed_effects(&db, f.campaign, encounter, prism, &active).await;
    let protected = send(&f, &f.dm, &command(&dm_view, "condition", charm.clone())).await;
    assert_eq!(protected.status(), StatusCode::CONFLICT);
    assert_eq!(body(protected).await["error"]["code"], "conflict");
    let mut contradicts = charm.clone();
    contradicts["defenseAttestation"] =
        json!({"kind":"effectState","effectTarget":EFFECT,"active":false});
    contradicts["reason"] = json!("Il velo risulterebbe assente");
    assert_eq!(
        send(&f, &f.dm, &command(&dm_view, "condition", contradicts))
            .await
            .status(),
        StatusCode::BAD_REQUEST
    );
    active[0]["suppressedBy"] = json!([Uuid::new_v4()]);
    seed_effects(&db, f.campaign, encounter, prism, &active).await;
    apply(&f, &f.dm, "condition", charm).await;
}
