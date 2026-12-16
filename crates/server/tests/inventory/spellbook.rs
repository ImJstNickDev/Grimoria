use super::*;

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL with permission to create test databases"]
async fn study_spends_the_selected_book_and_preserves_independent_preparations(db: PgPool) {
    let table = Table::new(db).await;
    let dm = &table.dm;
    let owner = &table.first;
    let pack_id = "official.phb-2024";
    let pack = Uuid::new_v4();
    let release = Uuid::new_v4();
    let historical_release = Uuid::new_v4();
    let class = "class.phb-2024.glass-scholar";
    let other_class = "class.phb-2024.loom-scholar";
    let slots = "progression.phb-2024.study-slots";
    let former = "spell.phb-2024.still-glass";
    let shared = "spell.phb-2024.thread-ward";
    let wrong = "spell.phb-2024.prism-cloud";
    let high = "spell.phb-2024.crystal-vault";
    let alternate = "spell.phb-2024.echo-bell";
    let a = "magic-item.phb-2024.glass-codex";
    let b = "magic-item.phb-2024.loom-codex";
    let reference =
        |entry| json!({"entryId":entry,"packId":pack_id,"packVersion":"1.0.0","revision":1});
    let historical_former =
        json!({"entryId":former,"packId":pack_id,"packVersion":"0.9.0","revision":1});
    let caster = json!({"spellcasting":{"ability":"int","slots":[{"level":1,"progression":{"target":slots}}],
        "castPolicy":{"version":1,"edition":"2024","ritual":"none","focusTags":[]}}});
    let book = |school: Option<&str>, spells: &[&str]| {
        let mut rule = json!({"version":1,"classes":[{"target":class}],"spells":spells.iter().map(|id| json!({"target":id})).collect::<Vec<_>>(),
            "extendsClassList":true,"minutes":1,"charges":1});
        if let Some(school) = school {
            rule["school"] = json!(school);
        }
        json!({"attunement":true,"charges":{"maximum":3,"recharge":"dawn"},"spellbookStudy":rule})
    };
    sqlx::query("INSERT INTO grimoria.catalog_packs (id,pack_id) VALUES ($1,$2)")
        .bind(pack)
        .bind(pack_id)
        .execute(&table.db)
        .await
        .unwrap();
    for (release, version) in [(release, "1.0.0"), (historical_release, "0.9.0")] {
        sqlx::query(
            "INSERT INTO grimoria.catalog_releases (id,pack_key,pack_id,version,name,manifest,digest)
                     VALUES ($1,$2,$3,$4,'Sintetico','{}',repeat('0',64))",
        )
        .bind(release)
        .bind(pack)
        .bind(pack_id)
        .bind(version)
        .execute(&table.db)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO grimoria.catalog_sources (release_id,source_id,name,edition,family)
                     VALUES ($1,'study','Fonte sintetica','2024','phb')",
        )
        .bind(release)
        .execute(&table.db)
        .await
        .unwrap();
    }
    sqlx::query(
        "INSERT INTO grimoria.campaign_catalog_locks (campaign_id,ruleset) VALUES ($1,'2024')",
    )
    .bind(table.campaign)
    .execute(&table.db)
    .await
    .unwrap();
    sqlx::query("INSERT INTO grimoria.campaign_catalog_packs (campaign_id,pack_id,release_id) VALUES ($1,$2,$3)")
        .bind(table.campaign).bind(pack_id).bind(release).execute(&table.db).await.unwrap();
    for (id, kind, data) in [
        (class, "class", caster.clone()),
        (other_class, "class", caster),
        (
            slots,
            "progression",
            json!({"levels":[{"level":1,"maximum":2}]}),
        ),
        (former, "spell", json!({"level":1,"school":"abjuration"})),
        (shared, "spell", json!({"level":1,"school":"abjuration"})),
        (wrong, "spell", json!({"level":1,"school":"illusion"})),
        (high, "spell", json!({"level":2,"school":"abjuration"})),
        (
            alternate,
            "spell",
            json!({"level":1,"school":"enchantment"}),
        ),
        (
            a,
            "magic-item",
            book(Some("abjuration"), &[shared, wrong, high, former]),
        ),
        (b, "magic-item", book(None, &[shared, alternate])),
    ] {
        sqlx::query("INSERT INTO grimoria.catalog_revisions (pack_key,entry_id,revision,fingerprint) VALUES ($1,$2,1,'synthetic')")
            .bind(pack).bind(id).execute(&table.db).await.unwrap();
        sqlx::query("INSERT INTO grimoria.catalog_entries (release_id,pack_key,entry_id,source_id,kind,revision,fingerprint,visibility,entry)
                     VALUES ($1,$2,$3,'study',$4,1,'synthetic','public',$5)")
            .bind(release).bind(pack).bind(id).bind(kind).bind(json!({"data":data})).execute(&table.db).await.unwrap();
        sqlx::query("INSERT INTO grimoria.catalog_translations (release_id,entry_id,language,name,description,aliases)
                     VALUES ($1,$2,'en',$2,'Contenuto sintetico','{}')")
            .bind(release).bind(id).execute(&table.db).await.unwrap();
    }
    sqlx::query(
        "INSERT INTO grimoria.catalog_entries (release_id,pack_key,entry_id,source_id,kind,revision,fingerprint,visibility,entry)
         SELECT $2,pack_key,entry_id,source_id,kind,revision,fingerprint,visibility,entry
         FROM grimoria.catalog_entries WHERE release_id=$1 AND entry_id=$3",
    )
    .bind(release)
    .bind(historical_release)
    .bind(former)
    .execute(&table.db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grimoria.catalog_translations (release_id,entry_id,language,name,description,aliases)
         SELECT $2,entry_id,language,name,description,aliases
         FROM grimoria.catalog_translations WHERE release_id=$1 AND entry_id=$3",
    )
    .bind(release)
    .bind(historical_release)
    .bind(former)
    .execute(&table.db)
    .await
    .unwrap();
    for (from, relationship, to) in [
        (class, "/spellcasting/slots/0/progression/target", slots),
        (
            other_class,
            "/spellcasting/slots/0/progression/target",
            slots,
        ),
        (shared, "addToSpellList", other_class),
        (a, "/spellbookStudy/classes/0/target", class),
        (a, "/spellbookStudy/spells/0/target", shared),
        (a, "/spellbookStudy/spells/1/target", wrong),
        (a, "/spellbookStudy/spells/2/target", high),
        (a, "/spellbookStudy/spells/3/target", former),
        (b, "/spellbookStudy/classes/0/target", class),
        (b, "/spellbookStudy/spells/0/target", shared),
        (b, "/spellbookStudy/spells/1/target", alternate),
    ] {
        sqlx::query("INSERT INTO grimoria.catalog_relations(release_id,entry_id,kind,target_release_id,target_entry_id) VALUES($1,$2,$3,$1,$4)")
            .bind(release).bind(from).bind(relationship).bind(to).execute(&table.db).await.unwrap();
    }
    for (entry, release) in [
        (class, release),
        (other_class, release),
        (former, historical_release),
        (shared, release),
    ] {
        sqlx::query("INSERT INTO grimoria.catalog_references (id,campaign_id,account_id,character_id,consumer,release_id,entry_id,revision)
                     VALUES ($1,$2,$3,$4,'character-test',$5,$6,1)")
            .bind(Uuid::new_v4()).bind(table.campaign).bind(owner.account).bind(owner.character)
            .bind(release).bind(entry).execute(&table.db).await.unwrap();
    }
    let class_key = |id| format!("{id}@{pack_id}@1.0.0@1/spells-prepared");
    let report = json!({"spellSelectionTracks":{
        (class_key(class)):[historical_former], (class_key(other_class)):[reference(shared)]
    }});
    sqlx::query("UPDATE grimoria.character_sheets SET mode='guided',build=$2,evaluation=$3,state=state||$4 WHERE character_id=$1")
        .bind(owner.character).bind(json!({"classes":[reference(class),reference(other_class)]})).bind(report)
        .bind(json!({"resources":[{"id":Uuid::new_v4(),"kind":"spellSlot","slotLevel":1,"current":2,"maximum":2}]}))
        .execute(&table.db).await.unwrap();
    let assign = |entry| json!({"kind":"assign","reward":{"kind":"grantItem","distribution":"each","quantity":1,"item":{"reference":reference(entry)}}});
    let first = table.ok(dm, owner, assign(a)).await["itemId"].clone();
    let second = table.ok(dm, owner, assign(b)).await["itemId"].clone();
    let choice = |item: &Value, spell, confirmed| {
        json!({"kind":"studySpellbook","itemId":item,"class":reference(class),
        "removed":historical_former,"prepared":reference(spell),"studyConfirmed":confirmed})
    };
    let inaccessible = table
        .intent(owner, owner, choice(&first, shared, true))
        .await;
    assert_eq!(
        table.submit(owner, owner, inaccessible, false).await.0,
        StatusCode::CONFLICT
    );
    for item in [&first, &second] {
        table
            .ok(
                owner,
                owner,
                json!({"kind":"equip","itemId":item,"equipped":true}),
            )
            .await;
        table.ok(dm,owner,json!({"kind":"attune","itemId":item,"attuned":true,"overrideReason":"Sintonia attestata al tavolo"})).await;
    }
    let gear = |view: &Value, id: &Value| {
        view["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == *id)
            .map(|row| row["gear"].clone())
            .unwrap()
    };
    let view = table.view(owner, owner).await;
    assert_eq!(
        gear(&view, &first)["spellbookStudy"][0]["removals"][0]["reference"],
        historical_former
    );
    assert_eq!(
        gear(&view, &first)["spellbookStudy"][0]["candidates"]
            .as_array()
            .unwrap()
            .len(),
        1,
        "{view}"
    );
    assert_eq!(
        gear(&view, &first)["spellbookStudy"][0]["candidates"][0]["reference"],
        reference(shared)
    );
    assert_eq!(
        gear(&view, &second)["spellbookStudy"][0]["candidates"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    sqlx::query(
        "UPDATE grimoria.catalog_entries SET visibility='dm' WHERE release_id=$1 AND entry_id=$2",
    )
    .bind(release)
    .bind(shared)
    .execute(&table.db)
    .await
    .unwrap();
    let restricted = table.view(owner, owner).await;
    assert_eq!(gear(&restricted, &first)["spellbookStudy"], json!([]));
    let candidates = &gear(&restricted, &second)["spellbookStudy"][0]["candidates"];
    assert_eq!(candidates.as_array().unwrap().len(), 1);
    assert_eq!(candidates[0]["reference"], reference(alternate));
    let manager = table.view(dm, owner).await;
    assert_eq!(
        gear(&manager, &first)["spellbookStudy"][0]["candidates"][0]["reference"],
        reference(shared)
    );
    let hidden = table
        .intent(owner, owner, choice(&first, shared, true))
        .await;
    assert_eq!(
        table.submit(owner, owner, hidden, true).await.0,
        StatusCode::CONFLICT
    );
    sqlx::query("UPDATE grimoria.catalog_entries SET visibility='public' WHERE release_id=$1 AND entry_id=$2")
        .bind(release).bind(shared).execute(&table.db).await.unwrap();
    for spell in [wrong, high, alternate, former] {
        let forbidden = table
            .intent(owner, owner, choice(&first, spell, true))
            .await;
        assert_eq!(
            table.submit(owner, owner, forbidden, false).await.0,
            StatusCode::CONFLICT
        );
    }
    let repeated_spell = table
        .intent(owner, owner, choice(&first, former, true))
        .await;
    assert_eq!(
        table.submit(owner, owner, repeated_spell, true).await.0,
        StatusCode::CONFLICT
    );
    let unconfirmed = table
        .intent(owner, owner, choice(&first, shared, false))
        .await;
    assert_eq!(
        table.submit(owner, owner, unconfirmed, false).await.0,
        StatusCode::BAD_REQUEST
    );
    let command = table
        .intent(owner, owner, choice(&first, shared, true))
        .await;
    let preview = table.submit(owner, owner, command.clone(), true).await;
    assert_eq!(preview.0, StatusCode::OK, "{}", preview.1);
    assert_eq!(
        gear(&table.view(owner, owner).await, &first)["charges"]["current"],
        3
    );
    let committed = table.submit(owner, owner, command.clone(), false).await;
    assert_eq!(committed.0, StatusCode::OK, "{}", committed.1);
    assert_eq!(
        table.submit(owner, owner, command.clone(), false).await,
        committed
    );
    let view = table.view(owner, owner).await;
    assert_eq!(gear(&view, &first)["charges"]["current"], 2);
    assert_eq!(gear(&view, &second)["charges"]["current"], 3);
    assert_eq!(
        gear(&view, &second)["spellbookStudy"][0]["candidates"][0]["reference"],
        reference(alternate)
    );

    let path = format!("characters/{}/runtime", owner.character);
    let checked = table.request(owner, Method::GET, &path, Value::Null).await;
    assert_eq!(checked.0, StatusCode::OK, "{}", checked.1);
    assert_eq!(
        checked.1["preparedSpells"][0]["prepared"],
        json!([reference(shared)])
    );
    table.ok(dm,owner,json!({"kind":"attune","itemId":first,"attuned":false,"overrideReason":"Sintonia cessata"})).await;
    let owner_view = table.view(owner, owner).await;
    assert_eq!(gear(&owner_view, &first)["spellbookStudy"], json!([]));
    assert_eq!(
        gear(&owner_view, &second)["spellbookStudy"][0]["candidates"][0]["reference"],
        reference(alternate)
    );
    let manager_view = table.view(dm, owner).await;
    assert_eq!(gear(&manager_view, &first)["spellbookStudy"], json!([]));
    assert_eq!(
        gear(&manager_view, &second)["spellbookStudy"],
        gear(&owner_view, &second)["spellbookStudy"]
    );
    let checked = table.request(owner, Method::GET, &path, Value::Null).await;
    assert_eq!(checked.0, StatusCode::OK, "{}", checked.1);
    assert_eq!(checked.1["preparedSpells"][0]["prepared"], json!([]));
    let path = format!("characters/{}/magic/options", owner.character);
    let options = table
        .request(
            owner,
            Method::POST,
            &path,
            json!({"spell":reference(shared)}),
        )
        .await;
    assert_eq!(options.0, StatusCode::OK, "{}", options.1);
    let sources: Vec<_> = options.1["options"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| &row["source"])
        .collect();
    assert_eq!(sources, vec![&reference(other_class)]);

    let revoked = table
        .request(
            dm,
            Method::DELETE,
            &format!("members/{}", owner.account),
            Value::Null,
        )
        .await;
    assert_eq!(revoked.0, StatusCode::NO_CONTENT, "{}", revoked.1);
    let read = table
        .request(
            owner,
            Method::GET,
            &format!("characters/{}/inventory", owner.character),
            Value::Null,
        )
        .await;
    let preview = table.submit(owner, owner, command.clone(), true).await;
    let retry = table.submit(owner, owner, command, false).await;
    for (status, response) in [read, preview, retry] {
        assert_eq!(status, StatusCode::NOT_FOUND, "{response}");
        assert_eq!(response["error"]["code"], "not_found");
    }
    assert_eq!(
        gear(&table.view(dm, owner).await, &first)["charges"]["current"],
        2
    );
}
