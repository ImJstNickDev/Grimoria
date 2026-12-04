# Copertura delle regole in gioco

Il [registro v1](coverage.v1.json) elenca le meccaniche qualificate dei punti ferita, di Character Runtime e di Rest & Recovery, con fonti, revisioni e prove sintetiche. La qualifica del ciclo prosegue quando una release introduce nuove meccaniche o interazioni fra fonti. [Session Cycle](../../docs/session-cycle-v05.md) · [Issue #381](https://github.com/ImJstNickDev/Grimoria/issues/381)

| Stato | Comportamento |
| --- | --- |
| `automatic` | Il server calcola o applica la regola da dati qualificati. |
| `interactive` | La persona autorizzata dichiara una quantità o compie una scelta. |
| `assisted` | Il server propone un esito qualificato e attende una conferma. |
| `manual-uncovered` | Il tavolo decide l'esito. La fonte o l'interazione richiede ancora qualifica. |
| `not-applicable` | La meccanica è esterna ai comandi PF della scheda personaggio in questa release. |

## Prove e fonti

Eseguire `cargo test --locked -p grimoria-compendium --test hit_points` per verificare i casi elencati nel registro. Il calcolo usa i tredici tipi 2024. Il server somma le componenti dello stesso tipo prima di applicare le difese al subtotale. Una componente Generico può usare una difesa qualificata valida per tutti i danni. Per un danno originale si applicano immunità, resistenza arrotondata per difetto e vulnerabilità, con una sola applicazione per ciascuna difesa. Il danno finale comunicato dal tavolo e il danno calcolato dal server consumano prima i PF temporanei. [Regole ufficiali 2024](https://www.dndbeyond.com/sources/dnd/br-2024/playing-the-game)

La modalità assistita usa il calcolo della modalità automatica e richiede conferma. Il Dungeon Master può dichiarare difese tipizzate per il personaggio e registrare il valore finale scelto al tavolo. Quando una condizione indeterminabile potrebbe cambiare il totale, il tavolo fornisce il valore finale. Questo percorso gestisce anche riduzioni, bonus e altre regole di danno che richiedono ancora qualifica.

Con `DATABASE_URL` puntato a un PostgreSQL 18 di prova e un ruolo che può creare database, eseguire `cargo test --locked -p grimoria-server --test game_hp -- --ignored` per verificare il flusso assistito e l'override del Dungeon Master.

Per i tiri contro morte eseguire anche `cargo test --locked -p grimoria-compendium --test life`. I comandi registrano il risultato naturale del d20 fisico e il totale. Un 20 naturale recupera 1 PF e un 1 naturale aggiunge due fallimenti. Tre successi stabilizzano e azzerano i contatori. A 0 PF un danno effettivo dopo le difese provoca un fallimento, due con un critico dichiarato. I PF temporanei assorbono il danno prima di valutare il residuo per la morte massiccia. Il terzo fallimento e la morte massiccia lasciano la scheda attiva in attesa di una decisione. Il Dungeon Master può revocare l’esito oppure confermare la morte e archiviare la scheda. Il recupero temporizzato del personaggio stabilizzato è affidato al tavolo.

Il corpus dei manuali del tavolo è l'insieme dei dodici archivi dell'indice Builder 1.3.0, incluse due dipendenze o raccolte ausiliarie. L'audit locale ha verificato digest e manifesti, quindi esaminato la struttura delle voci. I 26 riferimenti di tipo appartengono alle due edizioni del manuale base. Le difese strutturate si trovano nei blocchi statistiche di creature e PNG. L'attivazione automatica delle difese dei personaggi dai manuali del tavolo richiede dati dichiarativi qualificati. [Qualifica del Compendium](../compendium/manual-verification.md)

Nel repository locale dei manuali, `python mapping/audit_hit_points.py` riproduce `verifiche/hit-points-v0.5.0.json` partendo dall'indice esatto. L'audit riguarda i campi meccanici degli archivi. Le fonti, il testo, i riferimenti per singola voce e gli archivi restano nel repository locale.

## Statistiche e difese di Character Runtime

La proiezione privata della scheda calcola sul server i modificatori delle sei caratteristiche, le diciotto abilità, i sei tiri salvezza, l’iniziativa e la Percezione passiva. Usa il livello complessivo per la competenza e il livello d’acquisizione e la fonte per i singoli contributi. Per le schede guidate riusa punteggi, capacità e correzioni già registrati nella valutazione di costruzione o di migrazione. La trascrizione può dichiarare separatamente il grado di ciascuna abilità e tiro salvezza. Per le abilità si può indicare nessuna, mezza competenza, competenza o maestria. Per i tiri salvezza i gradi sono nessuna e competente. Il runtime combina i gradi trascritti con le acquisizioni successive qualificate e usa il livello corrente per il bonus. I gradi omessi restano da accertare, anche nelle vecchie schede. Una taglia con più alternative resta da determinare finché non è disponibile una scelta.

L’attivazione automatica copre le difese tipizzate dei modificatori già validati e le resistenze permanenti qualificate a partire dai riferimenti esatti di specie e lignaggi del tavolo. Un contenuto qualificato può dichiarare un modificatore `defense.<resistance|immunity|vulnerability>.<tipo|all>` con operazione `set`, valore `1` e senza unità. Le condizioni della costruzione devono essere valutate prima di registrare il beneficio attivo. Un testo descrittivo, una voce soltanto consultabile e una revisione nuova richiedono qualifica separata. Il server combina le difese attive con quelle dichiarate dal Dungeon Master una volta per tipo e categoria. Danno finale e override autorizzato registrano l’esito deciso al tavolo. La visibilità corrente limita le fonti della proiezione senza cambiare l'esito meccanico.

Il rapporto privato `verifiche/character-runtime-v0.5.1.json` registra manifesti e digest dei dodici archivi installabili, con 86 riferimenti controllati. Include le 35 ascendenze draconiche dei due manuali base e di Fizban, le tre eredità dei tiefling 2024, i tratti di resistenza verificati, le abilità canoniche delle due edizioni e le fonti qualificate per mezza competenza, iniziativa e competenza nei tiri salvezza. Riprodurre il rapporto dal repository locale dei manuali con `python mapping/audit_character_runtime.py`. Attivazioni di combattimento, incantesimi, sintonia e modificatori privi di condizioni valutabili restano nel perimetro manuale fino alla relativa qualifica.

Eseguire `cargo test --locked -p grimoria-compendium --lib builder::stats::runtime` per i casi sintetici delle statistiche. Il test di integrazione `game_hp_pack_resistance_applies_once_and_its_source_follows_visibility` richiede il PostgreSQL di prova e controlla danno, cumulo, visibilità, override e rimozione della fonte da una revisione successiva della scheda.

## Risorse e Ispirazione eroica

Saldo e capienza degli slot ordinari, di Pact Magic, dei dadi vita per tipo e delle altre risorse vengono dalla scheda persistente. Il Dungeon Master può correggere saldo e capienza. I giocatori con i permessi di campagna registrano consumi, recuperi manuali e conversioni qualificate. La registrazione di un recupero rappresenta una decisione del tavolo. Profilo mostra quantità e tipi di riposo quando disponibili. La dichiarazione e le opportunità contestuali sono descritte nel contratto dei riposi.

Rinascita Selvatica mantiene il limite di una conversione da Forma Selvatica verso uno slot di 1° livello per riposo lungo. Il limite si ripristina al riposo lungo dichiarato, dopo le eventuali operazioni antecedenti. Per la direzione da slot a Forma Selvatica gli usi devono essere esauriti e l’utente conferma il rispetto del limite per turno al tavolo. La concessione qualificata di Ispirazione eroica da Intraprendente si applica al riposo lungo dichiarato. La nuova concessione in eccedenza si può assegnare oppure scartare. L’Ispirazione resta binaria e il dado si rilancia fisicamente.

Il rapporto privato `verifiche/character-runtime-uses-v0.5.1.json` identifica dodici riferimenti esatti di risorse, conversioni e Ispirazione eroica nel manuale base 2024. Verifica inoltre digest e dati sulle cariche dei dodici archivi selezionati. Fra le 154 voci con capienza dichiarata, 32 non richiedono sintonia. Il runtime offre un saldo per quelle realmente possedute in un singolo esemplare. Dal repository locale dei manuali riprodurre il rapporto con `python mapping/audit_character_runtime_uses.py`. Eseguire `cargo test --locked -p grimoria-server --test game_hp runtime_ -- --ignored` sul PostgreSQL dedicato alla qualifica.

## Riposo breve e lungo

Il Dungeon Master dichiara il riposo, attesta le condizioni al tavolo e può motivare una deroga per i personaggi interessati, anche per il requisito minimo dei PF. La richiesta non avanza il tempo narrativo. I recuperi indipendenti sono immediati e quelli vincolati seguono la scelta del personaggio. Nel 2014 il lungo recupera fino a metà del livello complessivo in dadi vita, con minimo uno. Nel 2024 recupera tutti i dadi vita spesi. Nel breve ogni risultato fisico si registra per tipo e il calcolo usa il modificatore di Costituzione. Le schede incomplete mantengono le operazioni manuali già disponibili. [Riposi #102](https://github.com/ImJstNickDev/Grimoria/issues/102)

Rinascita Selvatica conserva gli slot creati non spesi e il riposo lungo ripristina il limite di creazione. Portento registra e conserva due d20 fisici, oppure tre con Portento Superiore. La lista preparata guidata segue per classe la capienza del Builder e i riferimenti esatti. Il Mago attinge al libro. Le preparazioni sempre disponibili conservano la fonte e una lista separata. Il registro elenca i limiti dei casi manuali e rimanda alla copertura da completare. [Copertura #387](https://github.com/ImJstNickDev/Grimoria/issues/387)

Dal repository locale dei manuali eseguire `python mapping/audit_rest_recovery.py` per riprodurre `verifiche/rest-recovery-v0.5.2.json`. Il rapporto verifica manifesti e digest dei dodici archivi selezionati e identifica le revisioni delle meccaniche riesaminate. Eseguire `cargo test --locked -p grimoria-compendium --test rests` per le regole pure e `cargo test --locked -p grimoria-server --test game_rest -- --ignored` con il PostgreSQL di prova per i flussi autorizzati, il rientro e la persistenza.

## Effetti operativi

Il registro distingue i modificatori esplicitamente dichiarati dal Dungeon Master dalle attivazioni automatiche con fonte versionata. Include la CA di Scudo, la velocità di Passo Veloce e la limitazione del movimento di Afferrato e Trattenuto per le revisioni qualificate dei due manuali base. Il test PostgreSQL `effects_recalculate_sheets_and_damage_with_private_revisioned_commands` verifica il ricalcolo, le difese tipizzate, il retry e la privacy delle fonti. Il rapporto privato `verifiche/effects-v0.5.2.json` conserva la provenienza delle voci esaminate. [Gestione operativa](https://github.com/ImJstNickDev/Grimoria/issues/415) · [Copertura generale delle condizioni](https://github.com/ImJstNickDev/Grimoria/issues/103)

## Estensione del registro

Per una nuova meccanica aggiungere un identificatore stabile, le fonti e revisioni, lo stato della meccanica e i casi sintetici eseguibili. Verificare anche la combinazione con le fonti già supportate, i limiti, la modalità assistita e l'override del Dungeon Master. Conservare l'esito sui pack reali nel repository locale e citare il nuovo rapporto dal registro. Se una fonte introduce una condizione che il server non sa valutare, registrare il caso e il percorso manuale. Un nuovo pack può estendere la copertura con dati e condizioni dichiarati.
