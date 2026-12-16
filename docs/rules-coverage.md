# Corpus dei manuali e copertura delle regole

Il censimento della v0.5.9 usa gli archivi esatti selezionabili in una campagna. Ogni fotografia registra pacchetto, versione, SHA-256, dipendenze, conteggi per categoria e collegamenti di variante o revisione. Il validatore canonico controlla anche i riferimenti dentro i dati strutturati. La selezione richiede una sola versione per pacchetto e identificatori di voce univoci. [Coverage Framework #442](https://github.com/ImJstNickDev/Grimoria/issues/442)

## Livello e modalità

Ogni obbligo ha un identificatore stabile, un dominio, una famiglia e almeno un riferimento alla revisione esatta di una voce. La scheda privata registra le primitive da cui dipende e gli altri obblighi pertinenti. La ricerca locale può mostrare tutti gli obblighi interessati da una primitiva e confrontarne i livelli fra due fotografie. [Schema v1](../contracts/rules/coverage-framework.schema.json) · [Fixture sintetica](../contracts/rules/coverage-framework.fixture.json)

| Livello | Riscontro richiesto |
| --- | --- |
| L0 · Consultabile | La voce è presente nella release e alla revisione dichiarate. |
| L1 · Strutturato | I campi meccanici rilevanti e dichiarati esistono nei dati della voce. |
| L2 · Integrato | Una prova collega i dati o il riferimento al comportamento del prodotto. |
| L3 · Eseguibile | Una prova è stata eseguita sul percorso operativo, con esito positivo. |
| L4 · Qualificato | Le prove di qualifica confermano il comportamento per l’ambito, le revisioni e le interazioni dichiarate. |

Il livello richiede ciascun riscontro precedente. Ogni prova vale per un obbligo e un livello espliciti. Ogni prova indica le stesse revisioni e lo SHA-256 degli archivi dell’obbligo. Se l’archivio cambia, l’audit richiede riscontri aggiornati anche a parità di versione e revisione. Un’interazione aiuta a trovare i casi da riesaminare e conserva i riscontri di ciascun obbligo. L4 richiede due attestazioni distinte con SHA-256. Il riesame della fonte ripete il controllo sul dato della revisione. La prova qualificante identifica il caso previsto, il comando eseguito e la riga di esito della suite. Entrambe indicano le interazioni provate. Se uno dei riscontri manca, è alterato o riguarda un altro caso, il rapporto mantiene il livello inferiore dimostrabile. Per verificare la regressione con e senza la prova finale, eseguire `python -m unittest discover -s scripts/tests -p test_rules_coverage.py`. [Audit v1](../scripts/rules_coverage.py)

Nel dettaglio dell’obbligo, `missingProofs` identifica i riscontri da rinnovare. Per esempio, se il digest del replay cambia, l’obbligo scende a L3 e la dashboard indica il replay. Il riesame della fonte rimane valido finché corrisponde alla revisione, al lock e al comportamento dichiarati.

La modalità indica come il tavolo gestisce l’obbligo. `automatic` applica la regola sul server. `interactive` richiede una scelta o un valore alla persona autorizzata, come il risultato di un dado fisico. `assisted` presenta un esito che richiede conferma. Con `manual-uncovered` il tavolo supplisce a una parte della meccanica che la piattaforma deve ancora rappresentare o eseguire. Per `not-applicable` il rapporto registra la motivazione e conta l’obbligo fra le esclusioni. [Registro delle regole in gioco](../contracts/rules/README.md)

## Perimetro e lacune

Gli archivi contengono voci di consultazione, dati meccanici e relazioni. L’inventario riporta i conteggi delle voci. Il censimento indica quanti obblighi sono stati identificati e quanti sono applicabili. Lo screening di tutte le voci registra i segnali strutturati o testuali nelle famiglie di attivazione, risorse, condizioni, movimento, tiri, modificatori, durate e acquisizioni. Una voce può comparire in più famiglie. Se i confini sono ancora aperti, il denominatore meccanico è `null` e il rapporto evita una percentuale complessiva. Una fonte `uncensused` è disponibile per l’inventario futuro. Una fonte `unverified` richiede un riscontro sulla disponibilità o provenienza. Le citazioni testuali senza collegamento restano nei riscontri privati dell’importatore. Per dichiarare un denominatore, occorre riesaminare ogni fonte registrata, ricondurre le voci alle revisioni e ai digest esatti e raccordare il registro precedente. Il raccordo verifica l’elenco e gli stati del registro precedente dal suo artefatto indicizzato. Una voce di consultazione che presenta segnali meccanici richiede un’attestazione sulle famiglie riesaminate, legata alla voce e al suo SHA-256. Se il riesame cita un’attestazione, l’audit ne verifica identità, digest e famiglie esaminate anche quando lo screening non rileva segnali. Un allegato mancante o incompatibile riapre il riesame. Per certificare il denominatore finale occorre un’attestazione verificabile per ogni voce consultiva, anche quando lo screening non ha individuato famiglie da controllare. Una voce nuova o cambiata riapre il censimento finché la revisione corrispondente viene esaminata.

La ricognizione comprende due pack candidati distinti, **Ravenloft: The Horrors Within** e **Van Richten’s Guide to Ravenloft**. La prima importazione usa il testo inglese e i dati strutturati della fotografia privata, con dipendenze fissate alla selezione di prova. Le illustrazioni e le traduzioni richiedono un passaggio di acquisizione dedicato. L’inventario dei manuali e la qualifica del comportamento al tavolo hanno riscontri distinti. [The Horrors Within #450](https://github.com/ImJstNickDev/Grimoria/issues/450) · [Van Richten #451](https://github.com/ImJstNickDev/Grimoria/issues/451)

Una voce operativa che documenta lo stesso obbligo già censito da una fonte canonica si registra come `reviewed` con `representedBy`. Ogni relazione indica l’ID dell’obbligo, il digest della sua definizione e la revisione canonica con i digest della voce e del relativo archivio. Il riesame della voce rappresentata richiede un’attestazione `represented-source-review` con i digest dei suoi passaggi pertinenti. L’audit controlla che la fonte canonica sia riesaminata e riferisca direttamente l’obbligo. La dashboard consente di aprire la voce canonica e l’obbligo mantenendo il perimetro delle prove associato alla fonte originale.

| Famiglia | Lacuna da qualificare |
| --- | --- |
| Condizioni e riposo | Livelli di Esaurimento e recupero secondo l’edizione. [#420](https://github.com/ImJstNickDev/Grimoria/issues/420) |
| Slot | Scelta di slot e budget con il Recupero Arcano e Naturale. [#421](https://github.com/ImJstNickDev/Grimoria/issues/421) |
| Recupero tra partecipanti | Beneficiari e dado fisico di Canto del Riposo. [#422](https://github.com/ImJstNickDev/Grimoria/issues/422) |
| Durate e modificatori | Termine delle riduzioni temporanee a PF massimi e caratteristiche. [#423](https://github.com/ImJstNickDev/Grimoria/issues/423) |
| Conversioni | Costo e beneficio atomici per la Fonte di Ispirazione 2024. [#424](https://github.com/ImJstNickDev/Grimoria/issues/424) |
| Riarmi | Disponibilità della capacità e saldo dei dadi psionici di Tasha. [#425](https://github.com/ImJstNickDev/Grimoria/issues/425) |

La ricognizione ha inoltre rilevato ricariche e azioni leggendarie da tracciare per creatura, reazioni contestuali da applicare prima dell’aggiornamento dei PF, benefici a un altro partecipante da consumare una sola volta e ricariche variabili con ultimo uso dell’istanza. Le relative issue della Development Pool descrivono i casi da qualificare. [Ricariche delle creature #453](https://github.com/ImJstNickDev/Grimoria/issues/453) · [Riduzione del danno #454](https://github.com/ImJstNickDev/Grimoria/issues/454) · [Aiutare un partecipante #455](https://github.com/ImJstNickDev/Grimoria/issues/455) · [Ricarica e ultimo uso #456](https://github.com/ImJstNickDev/Grimoria/issues/456)

Per le riserve che dichiarano `charges.spendPresence: worn`, il personaggio deve indossare l’esemplare prima di spendere cariche da Inventario, Risorse o Magia. La sintonia, quando richiesta, resta un requisito indipendente. Il recupero e la correzione seguono le proprie regole. Per Ring of the Ram il pagamento è un obbligo distinto dall’attacco a distanza contro una creatura e dal tentativo di rompere un oggetto. [Ricariche degli esemplari #456](https://github.com/ImJstNickDev/Grimoria/issues/456)

## Esito della selezione v0.5.9

Il Builder 1.4.0 e i complementi Ravenloft 1.1.0 costituiscono un lock di 14 release esatte, con 17.615 voci di cui 8.707 strutturate, 45 dipendenze e 51.631 relazioni esplicite. Due audit separati con gli stessi archivi e le stesse attestazioni hanno restituito file identici. La rimozione della prova di qualifica nella fotografia storica ha abbassato il relativo obbligo da L4 a L3, lasciando invariata la modalità. [Aggregato pubblico](../contracts/rules/coverage-v059.aggregate.json)

Nel campione sono identificati 22 obblighi, di cui 21 applicabili alle meccaniche e uno relativo alla consultazione nel Compendium. I livelli sono L0 per 10, L1 per 5, L3 per 5 e L4 per 2. Il registro precedente conserva tutti i 51 identificatori, con 6 raccordi parziali e 45 da raccordare. Diciassette fonti esterne attendono il censimento. Il denominatore complessivo delle meccaniche rimane ignoto.

I due obblighi L4 riguardano il contributo numerico di Scudo e il contributo alla velocità di cammino di Passo Veloce dopo l’applicazione autorizzata. Il confronto usa le stampe PHB 2014 e 2024, con gli ZIP originali 1.3.0 e i corrispondenti 1.4.0. In entrambe le edizioni, Scudo aggiunge 5 alla CA e Passo Veloce 10 piedi alla velocità di cammino. La prova verifica il cumulo fra le revisioni, il retry, la visibilità, il riavvio e la rimozione esplicita. Una fixture sintetica controlla anche la velocità di volo. Il riesame della fonte verifica le durate dichiarate, un round fino all’inizio del turno successivo per Scudo e un’ora per Passo Veloce. [Migrazione del runtime #445](https://github.com/ImJstNickDev/Grimoria/issues/445)

Su un clone di prova con i dodici pack del Builder già installati, l’Owner ha installato entrambi i Ravenloft e Il Dungeon Master ha selezionato il lock a quattordici release. Il collaudo ha controllato la ripetizione dell’importazione, il rifiuto del lock senza una dipendenza, la consultazione delle voci pubbliche, il fallback inglese e l’accesso alle voci riservate. [The Horrors Within #450](https://github.com/ImJstNickDev/Grimoria/issues/450) · [Van Richten #451](https://github.com/ImJstNickDev/Grimoria/issues/451)

## Qualifica delle nuove primitive Magia e Condizioni

| Famiglia | Percorso verificato con fixture sintetiche | Casi ancora al tavolo |
| --- | --- | --- |
| Concentrazione | Evento di danno, CD per edizione, PF temporanei, tiro fisico su circostanza ambientale dichiarata, scadenza durante turni effettivi, sospensione e rimozione selettiva | Scelta della CD ambientale e durate senza conversione qualificata |
| Reazione prima dei PF | Attesa persistente, dado fisico o dimezzamento dichiarato, costo di reazione e danno residuo atomici | Eventuali rilanci o effetti successivi che richiedono altre risorse o un bersaglio |
| Effetti | Modificatori numerici, dadi fisici, condizione legata a un’istanza di lancio, fine al danno o al tiro confermato a fine turno, fallimento automatico su una richiesta ordinaria | Prove sensoriali, trascinamento, inizio e cessazione della presa e altri inneschi da dichiarare al tavolo |
| Attacco fisico | Condizioni dell’attaccante e del bersaglio, visibilità nei due sensi, distanza per Prono, relazione con l’afferrante 2024 e critico condizionale dopo conferma del colpo | Geometria, osservatori, identità dell’afferrante, CA, colpo e totale di danno dichiarati al tavolo |
| Esaurimento | Livelli, PF massimi effettivi 2014, penalità 2024, riposo e resurrezione nelle due edizioni, attribuzione a privazione o soffocamento e recupero selettivo | Tempi, quantità necessarie, turni senza respiro, tiri di cura e contagio |

Le prove di runtime sintetiche verificano il comportamento attraverso scheda, combattimento, riposo e RTDungeon. Il rapporto del corpus associa a ogni obbligo il livello dimostrabile per le revisioni e i digest verificati. [Magia e condizioni](magic-conditions.md) · [Test PF e runtime](../crates/server/tests/game_hp.rs) · [Test del tiro fisico](../crates/server/tests/narrative_program/physical_attack.rs)

## Compatibilità degli adattatori Rules Parity

La release `1.6.0-alpha.10.consolidated.1` usa tabelle proprie per gli adattatori storici e le correzioni dell’equipaggiamento. Il confronto con il lock misto `alpha.9` ammette una corrispondenza quando la definizione, il pacchetto sorgente e le definizioni dei riferimenti risultano equivalenti negli archivi verificati. Il resolver richiede l’identità della fonte, la versione esatta del pacchetto e la revisione registrata nella tabella. [Adattatori storici](../contracts/rules/legacy-bindings.v1-1.6.0-alpha.10.consolidated.1.json) · [Correzioni dell’equipaggiamento](../contracts/rules/equipment-errata.v1-1.6.0-alpha.10.consolidated.1.json)

La release `1.6.0-alpha.11.consolidated.1` ripete il confronto sulle corrispondenze ammesse della release precedente. Ogni nuova emissione con versioni dei pacchetti diverse richiede le tabelle rigenerate sulle fonti verificate prima di compilare il binario di qualifica. [Adattatori storici alpha.11](../contracts/rules/legacy-bindings.v1-1.6.0-alpha.11.consolidated.1.json) · [Correzioni dell’equipaggiamento alpha.11](../contracts/rules/equipment-errata.v1-1.6.0-alpha.11.consolidated.1.json)

Il recupero di Ispirazione Bardica, Fonte d’Ispirazione e Rinascita Selvaggia usa una tabella dedicata ai riposi. Il confronto verifica l’intera definizione di ogni privilegio e conferma che le sole differenze nelle classi di appartenenza esprimono in oro lo stesso valore delle dotazioni iniziali. I recuperi continuano a richiedere i privilegi acquisiti sulla scheda e i pin della campagna. [Corrispondenze dei privilegi di riposo](../contracts/rules/rest-feature-bindings.v1-1.6.0-alpha.11.consolidated.1.json)

Sul lock `1.6.0-alpha.12.consolidated.1` il confronto delle definizioni e dei riferimenti conserva 138 corrispondenze [generali](../contracts/rules/legacy-bindings.v1-1.6.0-alpha.12.consolidated.1.json) e 19 [correzioni degli oggetti](../contracts/rules/equipment-errata.v1-1.6.0-alpha.12.consolidated.1.json). Per i tre privilegi del riposo la revisione 16 mantiene la semantica già verificata. Il nuovo profilo di addestramento delle classi collegate riguarda CA e uso dell’equipaggiamento. Il Builder legge quel profilo dalle definizioni delle 12 classi. [Corrispondenze dei riposi](../contracts/rules/rest-feature-bindings.v1-1.6.0-alpha.12.consolidated.1.json)

Rinascita Selvaggia consente di spendere uno slot per recuperare un uso di Forma Selvatica quando la riserva è a zero. Se l’incontro osserva il personaggio, la conversione richiede il suo turno effettivo e conserva un unico utilizzo tra Risorse e Riposi. Al tavolo fisico il giocatore conferma il limite. La conversione inversa mantiene la propria cadenza al riposo lungo. [Scenario di regressione](../crates/server/tests/game_rest/wild_resurgence.rs)

Per Velocità 2024 r16 il servizio degli effetti riconosce separatamente la revisione acquisita. La verifica riguarda i modificatori, le azioni consentite e la conseguenza di fine effetto. L’accesso tramite una classe e i costi della fonte di lancio richiedono le rispettive verifiche. La qualifica del comportamento sul nuovo lock richiede un’esecuzione con le revisioni importate.

La corrispondenza consente l’uso dell’adattatore per la revisione verificata. La qualifica del comportamento richiede prove eseguite sui digest del lock selezionato.

## Riprodurre l’audit

Per una PR di release interna con etichetta `area: release`, il job «Rust e PostgreSQL» conserva per tre giorni l’artefatto Linux `native-qualification-<commit>`. Contiene il server e il validatore Compendium compilati con le funzionalità predefinite, il commit esatto della PR, l’albero Git e la versione del compilatore. L’operatore può così ripetere sul portatile le prove del corpus privato usando i binari prodotti dal runner.

Scaricare l’artefatto del workflow riuscito, controllare che `commit` e `tree` corrispondano al checkout da qualificare, eseguire `sha256sum -c SHA256SUMS` nella directory estratta e rendere eseguibili i due programmi. Per la ricevuta locale registrare il run CI, i digest dei binari e il lock esatto usato dal replay.

Serve Python 3.11 o successivo e la CLI `grimoria-compendium` compilata con `cargo build --locked -p grimoria-compendium --bin grimoria-compendium`. Lo script pubblico accetta gli indici con i percorsi relativi alla radice degli archivi, la configurazione secondo lo schema v1 e le prove secondo `#/$defs/proofs`. `--artifact-root` indica la radice locale degli artefatti di qualifica e dell’inventario legacy. I file sono risolti sotto questa radice e verificati col digest del manifest. Accetta `--index` più volte per indici complementari nello stesso lock. `--history` aggiunge una fotografia precedente alla dashboard; si può ripetere per più fotografie. Gli input con la stessa fotografia, configurazione, evidenza e storico producono gli stessi file. [Audit v1](../scripts/rules_coverage.py)

Nel repository locale dei manuali, `python mapping/coverage_v059.py --product /percorso/Grimoria --cli /percorso/grimoria-compendium` prepara le prove e rigenera l’audit e la dashboard HTML. Le prove di integrazione usano `DATABASE_URL` con un PostgreSQL di test. La dashboard funziona come un file locale. Si può cercare una voce e filtrare per dominio, famiglia, livello, modalità, manuale, edizione, primitiva, issue o stato della revisione. Il confronto storico mostra cambiamenti alle voci e ai livelli di copertura fra le fotografie. L’aggregato pubblico è una proiezione a campi fissi di conteggi. Archivi, testi, traduzioni, revisioni per voce, attestazioni e dashboard appartengono al repository locale dei manuali.

## Esplorare le fotografie

Apri il file HTML generato in un browser. Le fotografie, gli stili, le font e lo script sono inclusi nel file. La dashboard si consulta offline. Per ricostruire il solo HTML da un rapporto già verificato usa, dal repository della piattaforma:

```sh
python scripts/rules_coverage.py \
  --render-report /percorso/audit.private.json \
  --history /percorso/fotografia-precedente.private.json \
  --dashboard /percorso/dashboard.private.html
```

Ometti `--history` per aprire un’unica fotografia. L’opzione è ripetibile. Il comando usa il rapporto verificato come fonte. Il percorso di audit completo continua a verificare archivi e prove quando rigenera il rapporto.

La panoramica mostra la parità qualificata se il rapporto conosce il numero degli obblighi applicabili nel corpus. «Da determinare» corrisponde a un denominatore assente. «Non applicabile» corrisponde a un perimetro verificato con zero obblighi applicabili. La qualifica del sottoinsieme censito si legge separatamente. Per esempio, nella v0.5.9 due obblighi L4 su ventuno applicabili censiti corrispondono al 9,52% del sottoinsieme censito. La parità del corpus in quella fotografia è indeterminata.

La sezione «Lotti di riesame» compare quando la fotografia contiene il riepilogo verificato della sua coda operativa. Riporta lotti assegnati, ricevute accettate, lotti parziali e voci in attesa all’interno di quella coda. La selezione di una fotografia storica mostra i dati registrati allora, se disponibili.

Le barre di riesame contano le voci attribuite a un esito. Lo stato consultivo conta come riesaminato nel riepilogo. La distribuzione della maturità conta ogni obbligo censito una volta nel livello più alto raggiunto. I livelli cumulativi contano anche gli obblighi che hanno superato la soglia selezionata. Le modalità di esecuzione hanno una distribuzione distinta. Le barre delle primitive contano le dipendenze dichiarate dagli obblighi e usano una scala comune. Le occorrenze candidate dallo screening si trovano nelle lacune dei Content Pack.

Lo screening orienta il riesame delle fonti. Una voce priva di segnali resta da classificare finché il controllo della fonte ne attesta la pertinenza o il carattere consultivo. Cinque sezioni di Van Richten prive di segnali hanno restituito nove obblighi e il riesame delle 487 sezioni residue ne ha individuati altri 87. Il controllo degli altri pack ha individuato falsi negativi nelle definizioni ereditate, nei modelli di oggetti e nelle azioni annidate. Il denominatore di Magia e Condizioni e quello del corpus complessivo restano da determinare. [Censimento Magia e Condizioni #457](https://github.com/ImJstNickDev/Grimoria/issues/457)

Dalla panoramica, seleziona un dominio o un manuale. Un dominio porta alle famiglie di obblighi. Un manuale porta alle categorie, alle voci e ai dati della release. Dal dettaglio di un obbligo seleziona un livello per consultare i riscontri richiesti. «Torna indietro» ripristina la fotografia, i filtri, la pagina e la posizione precedenti. Il campo di ricerca filtra la lista corrente quando può. Premi Invio per cercare in tutte le sezioni. I filtri avanzati nella lista mostrano i criteri attivi e permettono di rimuoverli separatamente.

Per confrontare due fotografie usa i due selettori nell’intestazione e apri Storico. L’espansione del corpus può cambiare il denominatore. Il confronto mostra separatamente le variazioni di inventario, gli obblighi aggiunti al censimento e le modifiche del denominatore verificato. Elenca anche i cambiamenti di livello o modalità e le prove che richiedono un nuovo riscontro. Dal dettaglio di una prova da riverificare si può aprire il riscontro della fotografia precedente.

Le schede delle evidenze mostrano descrizione, esito, requisiti, interazioni, revisioni, digest e percorso locale quando il rapporto lo include. Il percorso è testo consultabile. La risoluzione e verifica dei file locali avviene durante l’audit sotto la radice dichiarata. La dashboard riporta lo stato assegnato dall’audit e il risultato registrato dalla prova. Quando l’audit esclude una prova con un archivio non corrispondente, il dettaglio mostra il digest atteso e quello registrato nella prova.

### Conservazione dei dati della v0.5.9

| Dato o funzione v0.5.9 | Superficie | Modalità di accesso |
| --- | --- | --- |
| Fotografie, confronto | Intestazione, Storico | Selettori globali, conteggi e dettagli delle variazioni |
| Provenienza e perimetro | Provenienza, Panoramica | Fotografia, commit, data, modifiche locali, schema e denominatori |
| Obblighi e maturità | Obblighi | Lista paginata, dettaglio, riscontri per singolo livello |
| Domini, famiglie, modalità | Domini, Obblighi | Progresso, famiglie, filtri e distribuzioni |
| Primitive | Primitive, dettaglio obbligo | Impatto, disponibilità del registro e obblighi collegati |
| Fonti e revisioni degli obblighi | Dettaglio obbligo | Sezione Fonti e revisioni, collegamento alla voce |
| Interazioni e issue | Dettaglio obbligo, Domini | Collegamenti agli obblighi e alla pianificazione |
| Requisiti, prove e prove mancanti | Dettaglio obbligo, Evidenze | Livelli di maturità, digest, archivi ed esito del singolo riscontro |
| Voci, manuali ed edizioni | Manuali e pack, Entità | Release e categorie, ricerca e filtri della lista |
| Stato del riesame e segnali meccanici | Panoramica, Entità | Distribuzione, filtro e dettaglio della voce |
| Revisioni, digest e forme dichiarate delle voci | Dettaglio entità | Identità e forme dichiarate |
| Backlog e impatto | Lacune | Categorie, screening e famiglie degli obblighi da coprire |
| Registro precedente | Provenienza, dettaglio obbligo | Filtro per raccordo, riferimenti, test e obblighi associati |
| Fonti da censire o verificare | Provenienza, Lacune | Stato e motivazione della lacuna |
| Inventario release, dipendenze, relazioni, varianti | Dettaglio manuale | Informazioni della release e sezioni espandibili |
| Ricerca e filtri originali | Intestazione e liste | Titoli e identificatori, filtri contestuali e riepilogo dei criteri |
| Paginazione, voci aggiunte, aggiornate o rimosse | Entità, Storico | Fino a cinquanta righe per pagina, conteggi e liste delle variazioni |

### Prove della dashboard

```sh
python -m unittest discover -s scripts/tests -p test_rules_coverage.py
npm ci --prefix tests/builder
CHROMIUM=/usr/bin/chromium node tests/builder/rules-coverage-dashboard.mjs
```

Lo stesso test Chromium genera fotografie sintetiche dei perimetri ignoto, completo e non applicabile. Usa la fixture pubblica per navigare offline. Per rigenerare un HTML sintetico autonomo, eseguire `python scripts/tests/rules_coverage_dashboard_fixture.py dashboard.synthetic.html`. L’opzione `--scale` produce due fotografie sintetiche grandi per ripetere una prova di carico.

Quando la fotografia confronta il lavoro con le fonti operative del censimento precedente, la panoramica mostra quante revisioni sono state riesaminate per tutti i domini, quante sono parziali e quante attendono il controllo. Una voce con una prova pregressa può quindi avere ancora un riesame trasversale aperto. I livelli degli obblighi si leggono separatamente.

Le definizioni `equipment` con `data.fixedPackage` dichiarano il contenuto fisso tramite grant di oggetti e quantità. Il Builder assegna i pacchi chiusi. L’apertura avviene in Inventario tramite i riferimenti esatti della release acquisita. La prova sintetica copre quantità, accesso e retry. La qualifica sul corpus richiede una dotazione dichiarata nella fotografia candidata e il replay del suo inventario. [Inventario](inventory-economy.md#aprire-un-pacco)

La fotografia Rules Parity distingue le 5.746 voci operative Z8 già esaminate per Magia e Condizioni dal loro successivo riesame sull’intero regolamento. La proiezione pubblica di parità riporta soltanto i conteggi della coda storica. Il gate della v0.5.11 verifica il completamento di quel riesame insieme a revisioni, obblighi applicabili e prove sul candidato.


### Identità degli archivi e dell’indice

Il campo `lockSha256` dell’aggregato pubblico identifica la selezione degli archivi. `scripts/rules_coverage.py` ordina le release per `id` e `version`, conserva per ciascuna `id`, `version` e `sha256` e calcola il digest del loro array JSON. La serializzazione usa UTF-8, chiavi ordinate, indentazione di due spazi e un LF finale. Il release gate confronta questo digest con quelli dichiarati dall’audit e dalla qualifica.

Le prove di esecuzione conservano anche `lockIndex.sha256`, calcolato sui byte del file indice effettivamente aperto dal runner. Quel file include percorsi locali e dipendenze. Per verificare la provenienza di una prova si controllano il suo indice, i digest degli ZIP e l’identità della selezione pubblica ricavata dagli stessi archivi.

### Citazioni esterne al lock

Il tavolo autorizza l’inclusione nei quattordici pack privati delle schede o clausole necessarie a eseguire una regola del corpus. La stessa autorizzazione comprende le dipendenze transitive indispensabili e i rami facoltativi previsti dalle fonti. Per ogni collegamento il riesame conserva la voce che lo richiede, la stampa richiamata, l’edizione, l’identità canonica, la revisione e la provenienza. Prima di aggiungere una voce si verifica se il lock contiene già quella stampa e quegli obblighi. Le restanti parti del manuale citato conservano il loro stato esterno al corpus.

Il profilo importato a questo titolo serve alla regola che lo richiama. La selezione ordinaria nel Builder e nel Compendium richiede una propria fonte autorizzata. Per un’alternativa facoltativa, Il Dungeon Master sceglie il ramo nell’evento pertinente. La qualifica verifica sia l’esecuzione della scelta sia il decorso della scena quando il ramo resta inattivo. Il tracker conserva il lavoro di codifica, collegamento e prova ancora necessario dopo l’autorizzazione.

Il riesame di una citazione registra l’edizione, la voce del pack che la richiama e il motivo della decisione. Nella vista Provenienza si possono consultare le citazioni di contesto, le operazioni facoltative, le dipendenze operative e le ristampe individuate. Le operazioni facoltative e le ristampe conservano una verifica aperta finché il comportamento richiamato richiede lavoro. Le decisioni di solo contesto e di assenza di citazioni entranti valgono per la fotografia esaminata. Un archivio diverso o una prova mancante riportano in sospeso le fonti originarie. Il riepilogo pubblico contiene soltanto i conteggi per decisione.
