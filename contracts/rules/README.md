# Copertura delle regole in gioco

Il [registro v1](coverage.v1.json) elenca le meccaniche qualificate dei punti ferita, di Character Runtime, di Rest & Recovery, di Inventario e di Combat & Encounters, con fonti, revisioni e prove sintetiche. La qualifica del ciclo prosegue quando una release introduce nuove meccaniche o interazioni fra fonti. [Session Cycle](../../docs/session-cycle-v05.md) · [Issue #381](https://github.com/ImJstNickDev/Grimoria/issues/381)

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

Con Fonte di Ispirazione del 2024, il personaggio può spendere uno slot disponibile, ordinario o di Pact Magic, per recuperare un uso di Ispirazione Bardica. La conversione non richiede un’azione. Costo e recupero avvengono insieme e rimangono vincolati al saldo e al privilegio qualificato. [Fonte di Ispirazione #424](https://github.com/ImJstNickDev/Grimoria/issues/424)

I dadi psionici delle due sottoclassi di Tasha hanno riserve separate pari a due volte il bonus di competenza. Il riposo breve riabilita il recupero con azione bonus. Il personaggio usa l’azione bonus per accreditare un dado speso. Il riposo lungo riabilita la capacità e riempie la riserva. Il Dungeon Master può ripristinare separatamente l’uso della capacità. I privilegi base 2024 accreditano direttamente un dado speso al riposo breve. [Dadi psionici #425](https://github.com/ImJstNickDev/Grimoria/issues/425)

Il rapporto privato `verifiche/character-runtime-uses-v0.5.1.json` identifica dodici riferimenti esatti di risorse, conversioni e Ispirazione eroica nel manuale base 2024. Verifica inoltre digest e dati sulle cariche dei dodici archivi selezionati. Fra le 154 voci con capienza dichiarata, 32 non richiedono sintonia. La v0.5.1 esponeva il saldo per gli esemplari singoli. La v0.5.7 registra le cariche di ciascuna istanza e la sintonia. Dal repository locale dei manuali riprodurre il rapporto con `python mapping/audit_character_runtime_uses.py`. Eseguire `cargo test --locked -p grimoria-server --test game_hp runtime_ -- --ignored` sul PostgreSQL dedicato alla qualifica.

## Riposo breve e lungo

Il Dungeon Master dichiara il riposo, attesta le condizioni al tavolo e può motivare una deroga per i personaggi interessati, anche per il requisito minimo dei PF. La richiesta non avanza il tempo narrativo. I recuperi indipendenti sono immediati e quelli vincolati seguono la scelta del personaggio. Nel 2014 il lungo recupera fino a metà del livello complessivo in dadi vita, con minimo uno. Nel 2024 recupera tutti i dadi vita spesi. Nel breve ogni risultato fisico si registra per tipo e il calcolo usa il modificatore di Costituzione. Le schede incomplete mantengono le operazioni manuali già disponibili. [Riposi #102](https://github.com/ImJstNickDev/Grimoria/issues/102)

Rinascita Selvatica conserva gli slot creati non spesi e il riposo lungo ripristina il limite di creazione. Portento registra e conserva due d20 fisici, oppure tre con Portento Superiore. La lista preparata guidata segue per classe la capienza del Builder e i riferimenti esatti. Il Mago attinge al libro. Le preparazioni sempre disponibili conservano la fonte e una lista separata. Il registro elenca i limiti dei casi manuali e rimanda alla copertura da completare. [Copertura #387](https://github.com/ImJstNickDev/Grimoria/issues/387)

Il Recupero Arcano e il Recupero Naturale propongono la scelta degli slot ordinari effettivamente spesi dopo aver accreditato il recupero autonomo di Pact Magic. Ogni privilegio fissa la classe di riferimento e la cadenza. La somma dei livelli scelti può raggiungere la metà arrotondata per eccesso del livello di quella classe e ogni slot può essere al massimo di 5° livello. La conferma richiede l’attività prevista dalla fonte, se presente. Una scelta saltata conserva l’uso. Il Dungeon Master può confermare per i partecipanti selezionati che è iniziato un nuovo giorno di gioco per il Recupero Arcano del 2014. Le altre revisioni qualificate ripristinano l’uso al riposo lungo. [Recupero degli slot #421](https://github.com/ImJstNickDev/Grimoria/issues/421)

Il Dungeon Master può indicare a ciascun beneficiario un solo Canto del Riposo v2014 eseguito da un partecipante idoneo allo stesso riposo breve. La selezione registra che il personaggio soddisfa i requisiti del canto verificati al tavolo. Dopo aver recuperato PF con i Dadi Vita, il beneficiario può registrare il risultato fisico del dado aggiuntivo se ha ancora PF da recuperare. La cura rispetta il massimo e il riepilogo individuale conserva il tiro senza esporre le schede degli altri partecipanti. [Canto del Riposo #422](https://github.com/ImJstNickDev/Grimoria/issues/422)

Il Dungeon Master registra in Effetti l’entità osservata di una riduzione dei PF massimi o di una caratteristica e seleziona la fonte qualificata. Il server conserva il valore di base e ricalcola il valore effettivo con le riduzioni individuali in corso. Ogni riduzione segue la propria scadenza. I riposi fuori da un’area richiedono la conferma per l’istanza pertinente. Un vincolo legato a una condizione controlla l’istanza originaria della condizione. Gli esiti a zero, le nuove riduzioni periodiche e i rimedi che richiedono una procedura speciale si risolvono al tavolo. [Riduzioni temporanee #423](https://github.com/ImJstNickDev/Grimoria/issues/423)

Dopo un lancio confermato, Il Dungeon Master può rimuovere una riduzione della scheda quando la sua fonte autorizza il rimedio alla revisione fissata. Se la fonte ammette una magia equivalente, Il Dungeon Master registra il motivo. Il comando richiede di scegliere una sola conseguenza e confermare il contatto. Ripristinare il massimo lascia invariati i PF correnti. Le riduzioni che dipendono da una condizione o da una procedura speciale seguono la propria scadenza.

Una riduzione può terminare insieme alla propria condizione originaria. Il Dungeon Master collega le due istanze in Effetti dopo aver risolto il valore al tavolo. La rimozione della condizione termina soltanto le riduzioni dipendenti. Se la fonte fa terminare la condizione con il riposo, il server ricalcola il massimo prima di applicare la cura prevista dal riposo. Una fonte che richiede un ulteriore riposo lungo mantiene la riduzione fino a quella dichiarazione.

Dal repository locale dei manuali eseguire `python mapping/audit_rest_recovery.py` per riprodurre `verifiche/rest-recovery-v0.5.2.json`. Il rapporto verifica manifesti e digest dei dodici archivi selezionati e identifica le revisioni delle meccaniche riesaminate. Eseguire `cargo test --locked -p grimoria-compendium --test rests` per le regole pure e `cargo test --locked -p grimoria-server --test game_rest -- --ignored` con il PostgreSQL di prova per i flussi autorizzati, il rientro e la persistenza.

## Effetti operativi

Il registro distingue i modificatori esplicitamente dichiarati dal Dungeon Master dalle attivazioni automatiche con fonte versionata. Include la CA di Scudo, la velocità di Passo Veloce e la limitazione del movimento di Afferrato e Trattenuto per le revisioni qualificate dei due manuali base. Il test PostgreSQL `effects_recalculate_sheets_and_damage_with_private_revisioned_commands` verifica il ricalcolo, le difese tipizzate, il retry e la privacy delle fonti. Il rapporto privato `verifiche/effects-v0.5.2.json` conserva la provenienza delle voci esaminate. [Gestione operativa](https://github.com/ImJstNickDev/Grimoria/issues/415) · [Copertura generale delle condizioni](https://github.com/ImJstNickDev/Grimoria/issues/103)

## Inventario ed equipaggiamento

Equipaggiare un'armatura o uno scudo sostituisce la precedente istanza della stessa categoria. Il server ricalcola CA, bonus tipizzati, modificatori dell’armatura e preferiti offensivi. Gli attacchi espongono i dettagli autorizzati dell’arma, inclusi competenza, maestria, portata, gittata, dadi e proprietà. Accurata mostra la scelta fra Forza e Destrezza con la stessa caratteristica per attacco e danno. Versatile mostra la formula a due mani. Gli stili numerici qualificati si applicano alla variante pertinente. Il Dungeon Master può registrare un'eccezione motivata. Le correzioni finali di CA della scheda conservano precedenza. Le fonti riservate contribuiscono ai totali e i dettagli rimangono soggetti all'identificazione.

La sintonia usa il riposo breve dichiarato più recente e una scelta per partecipante. Le classi qualificano le estensioni della capienza per acquisizione e revisione. La v0.5.7 conserva il saldo di ciascuna istanza, espone le quantità ambigue al Dungeon Master per riconciliazione e riusa il motore delle risorse per consumo e recupero. Il recupero automatico richiede l'importo fisso e il tipo di riposo dichiarati dalla definizione. L'alba e le ricariche a dado si registrano dopo la risoluzione al tavolo. Le pozioni qualificate usano un totale fisico con bonus e il motore PF. La Perla del Potere usa il motore delle risorse per uno slot speso fino al 3° livello. Il permesso Usa consente la conseguenza specifica dell’oggetto dopo la verifica del costo. I comandi per modificare direttamente PF o risorse conservano i propri permessi.

Nel Git privato dei manuali, `python mapping/audit_inventory.py` rigenera `verifiche/inventory-v0.5.7.private.json`. L’audit verifica i digest dei 12 archivi Builder 1.3.0 e 36 revisioni individuali. Tra le 154 voci con capienza tipizzata, 148 ricaricano all'alba e 6 consumano le cariche senza recupero. Le verifiche includono armatura, scudo, arma marziale, modificatori magici, quattro pozioni, Perla del Potere e Artefice di Tasha e Forge. Eseguire `cargo test --locked -p grimoria-server --lib equipment::tests` per i casi puri e `cargo test --locked -p grimoria-server --test game_hp equipment:: -- --ignored` su PostgreSQL di prova per migrazione, sintonia, visibilità, statistiche e uso atomico. [Equipaggiamento #388](https://github.com/ImJstNickDev/Grimoria/issues/388) · [Uso e sintonia #389](https://github.com/ImJstNickDev/Grimoria/issues/389)

La prova sintetica dello studio rifiuta la sostituzione con una nuova versione della stessa magia già preparata. Verifica anche il consumo atomico, la sintonia dell’esemplare usato e le acquisizioni indipendenti. Su PostgreSQL di prova, eseguire `cargo test --locked -p grimoria-server --test inventory spellbook:: -- --ignored`. [Studio dei grimori](../../docs/inventory-economy.md#ricariche-ultimo-utilizzo-e-studio-dei-grimori)

## Combattimento ed effetti per turno

Il Dungeon Master applica danni, cure, PF temporanei e correzioni alle singole creature, anche con una riga di iniziativa di gruppo. Il calcolo usa lo stesso motore PF della scheda e le difese tipizzate dello stat block versionato. La modalità assistita richiede conferma dell’anteprima. In manuale il tavolo dichiara il danno finale. Il Dungeon Master può correggere le difese, registrare una deroga motivata per una condizione e dichiarare la morte. I PF dei personaggi si aggiornano dal percorso della scheda.

Il tracciamento di azione, azione bonus, reazione e movimento è facoltativo. La reazione si rinnova all’inizio del turno del suo titolare. Velocità, Lentezza e le condizioni qualificate influiscono sui contatori e sulle statistiche pertinenti. La registrazione di Scatto aumenta il movimento disponibile in base alla velocità effettiva. Azione Impetuosa registra il consumo al livello della scheda e si rinnova dichiarando un riposo breve o lungo. Gli equipaggiamenti qualificati partecipano al calcolo di CA, velocità e opzioni. Il Dungeon Master può correggere i contatori e definire capacità, fonti, ripristini e restrizioni. Terreno, esiti fisici, combinazioni contestuali e attivazioni ulteriori seguono le decisioni del tavolo.

La selezione della velocità per ogni Scatto della creatura usa il regolamento 2024 fissato all’avvio dell’incontro. Il test `revised_dash_choices_keep_known_and_attested_quotas_separate` verifica il ricalcolo nella modalità scelta quando cambia la velocità. Il test `revised_dash_choices_use_the_pinned_table_and_one_movement_ledger` esercita le scelte del controllore e del Dungeon Master, il retry, la correzione e il nuovo turno. La policy approvata riserva il bonus di ogni Scatto alla modalità scelta. Con cammino di 30 piedi, volo di 60 e 35 piedi già percorsi in volo dopo uno Scatto in volo, il saldo per il cammino è zero. La distanza percorsa nel turno è condivisa. La qualifica sui pack si registra dopo il replay nativo. [Guida a Combattimento](../../docs/combat-encounters.md)

Gli effetti dei personaggi si conservano sulla scheda. Il Dungeon Master può riammettere una creatura da un incontro concluso e conservare i suoi effetti sospesi. Indica il ritorno dell’attivatore, l’inizio o la fine del turno come ancoraggio. Un turno saltato o rivisitato rimane fuori dal conteggio. Dopo la conclusione il residuo resta sospeso, e la scheda mostra «Attivo». La ripresa esplicita associa l’effetto allo stesso ancoraggio disponibile oppure a quello indicato dal Dungeon Master. Il pannello indica «Ultimo round» prima della scadenza. Le identità degli altri partecipanti sono assenti dai dettagli che il giocatore riceve sugli effetti.

`python mapping/audit_combat.py` rigenera `verifiche/combat-v0.5.8.private.json` nel repository locale dei manuali. L’audit verifica i digest e i manifesti dei dodici archivi selezionati, 1.188 stat block, 3.397 riferimenti di difesa e 40 revisioni individuali. L’indice ha SHA-256 `5042a6f00f6021a701092a6629345af664165d1bd71949142fdf93d02a5a3a91`. Eseguire `cargo test --locked -p grimoria-server --lib combat::` per le regole pure e `cargo test --locked -p grimoria-server --test game_hp combat_effects_share -- --ignored` su PostgreSQL di prova per la qualifica del ciclo di vita, delle revisioni e della privacy. [Scadenze #104](https://github.com/ImJstNickDev/Grimoria/issues/104) · [Sospensione #105](https://github.com/ImJstNickDev/Grimoria/issues/105) · [Economia del turno #386](https://github.com/ImJstNickDev/Grimoria/issues/386)

## Estensione del registro

Per una nuova meccanica aggiungere un identificatore stabile, le fonti e revisioni, lo stato della meccanica e i casi sintetici eseguibili. Verificare anche la combinazione con le fonti già supportate, i limiti, la modalità assistita e l'override del Dungeon Master. Conservare l'esito sui pack reali nel repository locale e citare il nuovo rapporto dal registro. Se una fonte introduce una condizione che il server non sa valutare, registrare il caso e il percorso manuale. Un nuovo pack può estendere la copertura con dati e condizioni dichiarati.

## Fondamenta della v0.5.9

Il registro storico della v0.5.8 contiene 51 obblighi. Il nuovo inventario associa obblighi verificabili alle revisioni delle fonti, distingue maturità ed esecuzione e conserva l’esito delle revisioni private. Le definizioni operative e le famiglie ancora indisponibili sono elencate nel registro delle primitive. La parità del ciclo richiede un censimento completo e prove pertinenti per tutti gli obblighi applicabili. [Registro delle primitive](registry.v1.json) · [Formato del rapporto](coverage-framework.schema.json) · [Dashboard e riproduzione](../../docs/rules-coverage.md)

## Raccordo Magic & Conditions

Le 51 righe di `coverage.v1.json` conservano i risultati storici. Ogni fotografia successiva registra il raccordo per riga e le prove ancora pertinenti alla revisione corrente. Un riferimento parziale indica quali obblighi restano da verificare. La dashboard permette di passare dal registro alla singola prova. Gli archivi, i dettagli delle fonti e la fotografia con le singole voci restano nel workspace privato. [Dashboard e metriche](../../docs/rules-coverage.md) · [Regole di lancio](../../docs/magic-conditions.md)

## Corrispondenze Rules Parity

Per la formazione in armature e scudi, il runtime verifica la revisione acquisita della classe e legge le competenze effettive della scheda. Sul candidato alpha.11 il registro dedicato conserva le dodici revisioni di classe verificate per questa regola. Una fonte sconosciuta o una scheda priva del rapporto conserva lo stato indeterminato. [Registro di compatibilità della formazione](armor-training-bindings.v1-1.6.0-alpha.11.consolidated.1.json)

Ogni tabella di compatibilità associa il digest dell’identità della fonte alla revisione selezionata e alla revisione del comportamento qualificato. Il resolver usa la tabella della versione esatta. La corrispondenza resta valida soltanto per la revisione indicata.

Il [registro degli adattatori di effetto](qualified-effect-bindings.v1.json) associa una tupla `EntryRef` esatta a un adattatore già implementato. I binding di *Velocità* collegano soltanto i modificatori attivi e l’azione aggiuntiva limitata. La durata e la conseguenza di fine effetto provengono dalla dichiarazione del lancio. Le regole di accesso e le altre clausole dello stesso incantesimo hanno verifiche proprie.

| Lock | Ingressi conservati | Cambiamenti supplementari riesaminati | Ritiri verificati | SHA-256 della tabella |
| --- | ---: | ---: | ---: | --- |
| `1.6.0-alpha.1` | 175 | 0 | 1 | `42593a101df53cfeb4570891029f9036575ea4586b418202afb6e895f2246604` |
| `1.6.0-alpha.2` | 173 | 2 | 1 | `d5231d97ef230a3b13263a062e251989a5d3583ca686df95891f87dc80681298` |
| `1.6.0-alpha.3` | 169 | 6 | 1 | `e161781a992a79c49c42f742a2ebff780566c96768f32e87b6285ab545971348` |
| `1.6.0-alpha.4` | 169 | 6 | 1 | `6e3b9b2330832ceb16ebbddf41f2a28ae1e4dde901943eb3df20fb641097dfbc` |

L’audit confronta le 176 fonti della tabella Z8 con gli archivi verificati di ogni lock. Le due modifiche deliberate in alpha.2 aggiungono una risorsa di trasformazione a una progressione e tre azioni a una capacità acquisita. I precedenti adattatori continuano a leggere l’acquisizione e i rispettivi saldi. I report con i riferimenti e i digest degli archivi sono conservati nel repository privato dei manuali.

L’audit dell’equipaggiamento verifica 22 correzioni storiche. Mantiene consultabili 13 gruppi di varianti e sopprime i modificatori appiattiti di 5 definizioni. Le dichiarazioni contestuali disponibili in ciascun lock gestiscono direttamente le altre definizioni. Le varianti concrete mantengono le proprie revisioni e meccaniche.

| Lock | Correzioni storiche | Regole dichiarative | SHA-256 della tabella |
| --- | ---: | ---: | --- |
| `1.6.0-alpha.1` | 19 | 3 | `7fa8295b6cb4c30fa4d5016dfa6d7ad3d7e4829cdffc2a5910441fdb3f6afac3` |
| `1.6.0-alpha.2` | 18 | 4 | `c1b5b1a1011730349a5679d2ae94f8e0bd9556fdd919a5b6544d86f9bdcfcf70` |
| `1.6.0-alpha.3` | 18 | 4 | `eeb28738458019cc3ec23d78bf01b9b7c51b3937c7fca23a8886ee13131dccca` |
| `1.6.0-alpha.4` | 16 | 6 | `84abeca558a68c4364abc77b2dad082ede00204972b7f7b5c323e8cfe00413fe` |

Alpha.4 rimuove i campi meccanici di due voci di gruppo nei dati sorgente. Le varianti concrete mantengono le proprie definizioni.

Il lock `1.6.0-alpha.6` conserva quattro release esatte `alpha.5` e ne seleziona dieci `alpha.6`. Verifica 167 corrispondenze equivalenti, otto modifiche supplementari e un ritiro. Due modifiche applicano l’esclusione delle opzioni già acquisite alle scelte di Metamagia esistenti.

| Release nel lock | Corrispondenze | SHA-256 della tabella |
| --- | ---: | --- |
| `1.6.0-alpha.5` | 151 | `4a233a77e2c62e72cdfbbd3955757704537a4e9e835777f8b29bf496b40c7a7b` |
| `1.6.0-alpha.6` | 24 | `d7d232ec591bfdcdaedf2df3631f574d5bfa4fa0a96f943f5cd6f9cc00629f44` |
| Correzioni dell’equipaggiamento `1.6.0-alpha.6` | 16 | `38408367d26f58d1fb961d2ed0bdcee1abbb8ead139b040997db48df9c047d7f` |
