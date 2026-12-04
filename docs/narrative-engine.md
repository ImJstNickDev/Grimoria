# Narrative Engine

Nella Libreria di RTDungeon, **Nuova esperienza** apre il Block Editor. Il Dungeon Master può conservare una bozza incompleta, controllarne la validità, provarla con partecipanti virtuali e avviarla per i personaggi scelti. La [matrice delle primitive e gli esempi di composizione](narrative-primitives.md) descrivono i comandi e i percorsi da costruire al tavolo.

## Definizione e avvio

Il formato v1 identifica il registro, la versione delle primitive, le variabili, il nodo d’ingresso e le connessioni fra le uscite e i nodi successivi. La disposizione verticale del Block Editor è una vista di questo grafo. I rami condividono un punto di convergenza quando la struttura lo permette. Un editor che incontra una struttura che non può rappresentare conserva la definizione originale. La modalità Nodi apre direttamente il grafo e ne sottopone le modifiche allo stesso validatore.

Il salvataggio modifica la bozza con controllo della revisione attesa. All’avvio il server valida tipi, porte, riferimenti, versioni, aciclicità e raggiungibilità. Congela la revisione dell’esperienza e le revisioni dei documenti o delle sequenze richiamati. Ogni esecuzione ha un’identità, un pubblico e uno stato propri. Il Dungeon Master può correggere un errore indicato su un blocco e validare di nuovo prima di pubblicare.

## Dal grafo al tavolo

Il server esegue le operazioni pronte e salva in PostgreSQL le posizioni, le variabili, i risultati consolidati e le attese. Un percorso può riguardare un singolo personaggio. Le interazioni di gruppo raccolgono le risposte secondo la regola del blocco. Un punto di sincronizzazione esplicito riunisce i partecipanti ancora attivi. Pareggi e quorum mancanti possono richiedere l’intervento del Dungeon Master.

- **Diretta e Live.** Un blocco pubblica attraverso il Program esistente. Per una sequenza avvia la timeline di Synchronized Live e può attendere la conclusione naturale oppure seguire un’uscita per l’interruzione. Il buffering di un tablet resta locale. Una sostituzione manuale conserva le richieste pendenti. Se un blocco successivo tenta di sovrascrivere il nuovo Program, il monitor indica il conflitto. Il Dungeon Master riprende la Diretta e ritenta il blocco per il pubblico interessato.
- **Tiri fisici.** Il servizio di tiri restituisce il totale comunicato dal giocatore. La regola configurata può selezionare un ramo oppure attendere la decisione del Dungeon Master. Il tiro e la sua accettazione nell’istanza vengono salvati nella stessa transazione. Una correzione successiva conserva sia il risultato consolidato sia la correzione. Nessun ramo già completato viene rieseguito.
- **Reveal e votazioni.** Il giocatore riceve la domanda, le proprie risposte e i contenuti del proprio percorso. La consegna del segreto crea una pubblicazione autorizzata per i destinatari sbloccati. Il Dungeon Master sceglie separatamente se farla apparire nell’Inventario. I conteggi divulgabili vengono costruiti sul server. L’identità del personaggio e l’iscrizione corrente regolano la visibilità anche dopo una riconnessione.
- **Ricompense materiali.** Il runtime delega assegnazioni di istanze, accrediti e concessioni sulle proprietà al servizio Inventario. La simulazione calcola la distribuzione sullo stesso contratto. Una ricompensa totale dopo percorsi individuali richiede una convergenza. [Esempio del forziere](inventory-economy.md#ricompensa-narrativa)
- **Conseguenze.** L’Ispirazione Eroica passa attraverso il comando di Character Runtime con i controlli sulla scheda e sul ruolo del Dungeon Master. L’identità del comando comprende istanza, attivazione, operazione e, quando pertinente, personaggio. Un errore conserva l’effetto pendente e le ricevute delle operazioni già applicate.
- **Simulazione privata.** La simulazione usa lo stesso interprete con personaggi virtuali e un adattatore che registra gli esiti simulati. I comandi, le pubblicazioni simulate e le proiezioni di prova sono privati al Dungeon Master che le ha avviate. Il monitor consente di inserire un totale fisico, confermare una risposta e seguire il percorso risultante.

## Orologio, permessi e recupero

La pausa conserva il tempo restante delle attese narrative relative. La durata massima dell’istanza è una scadenza assoluta di trenta giorni. La timeline multimediale mantiene il suo stato autorevole. Nel monitor il Dungeon Master può risolvere un’attesa, intervenire sulle risposte, revocare un destinatario, sospendere, riprendere o concludere. La perdita del ruolo o dell’iscrizione del Dungeon Master sospende la conduzione. Un altro Dungeon Master può assumersela con una ripresa esplicita, registrata nello storico.

Un solo worker per processo interroga le scadenze indicizzate e i segnali PostgreSQL ogni 250 ms. Quando riparte, usa lo stato durevole e le ricevute dei domini. Le transazioni serializzano i comandi concorrenti. Il monitor presenta prima le esecuzioni attive e consente di sfogliare quelle precedenti. Il frontend rilegge le proiezioni autorizzate all’invalidazione Socket.IO e al rientro. Lo storico registra autore, istanza, revisione e interventi. Le informazioni interne al percorso restano riservate ai Dungeon Master.

## Contratto per gli altri editor

Le route sono relative a `/api/v1/campaigns/{campaign}/narrative`. Il chiamante usa una sessione di campagna autenticata. Per i comandi mantiene lo stesso `commandId` nel retry della stessa intenzione e invia `protocolVersion` ed `expectedMembershipEpoch`.

| Operazione | Route e controllo |
| --- | --- |
| Leggere il catalogo o validare una bozza | `GET /engine/registry`, `POST /engine/validate`. Errori e avvisi identificano blocco e campo. |
| Simulare | `POST /engine/simulations` con grafo e numero di partecipanti virtuali. |
| Avviare | `POST /engine/runs` con definizione, revisione, pubblico, policy delle richieste e revisione attesa del Program. |
| Consultare | `GET /engine/runs` e `GET /engine/runs/{id}` restituiscono la proiezione autorizzata. |
| Rispondere o intervenire | `PUT /engine/runs/{id}` con azione, revisione attesa e identificativo di attivazione quando richiesto. Per un giocatore vale la revisione della sua proiezione. Per il Dungeon Master vale quella dell’istanza. |

La v1 ammette 32 esecuzioni reali attive per campagna e 8 simulazioni attive per Dungeon Master. I limiti dei grafi e delle attivazioni sono nella [matrice del registro](narrative-primitives.md). La [qualifica integrata](https://github.com/ImJstNickDev/Grimoria/issues/432) raccoglie scenari, misure e limiti del banco. Per il ripristino occorrono il database e il volume dei media dello stesso backup. [Aggiornamento e backup](deploy.md#aggiornare-alla-v055)

## Qualifica della v0.5.5

| Scenario | Risultato osservato |
| --- | --- |
| A · Il sigillo del corvo | Due totali fisici, 18 e 11, hanno aperto il sigillo per un personaggio e avviato la visione cinematografica per l’altro. La CD privata è rimasta assente dalle proiezioni dei giocatori. Una correzione a 9 dopo la chiusura ha conservato il percorso già eseguito. |
| B · Il bivio | Voto privato modificabile, aggregato calcolato sul server, pareggio, scadenza, quorum, astensione e risoluzione esplicita del Dungeon Master. Il secondo Dungeon Master ha osservato la risposta autorizzata. |
| C · La parola dimenticata | Il confronto della parola sul server ha selezionato il sigillo oppure l’indizio. La risposta HTTP e l’invalidazione del giocatore non contenevano il segreto prima del reveal. |
| D · Visioni individuali | Tre personaggi hanno raggiunto rami separati e si sono ricongiunti dopo l’ultima risposta. Una selezione nominativa ha ristretto il percorso al pubblico iniziale. Il personaggio escluso è rimasto privo di richiesta e di accesso anche conoscendo l’ID. |
| E · Presentazione cinematografica | La sequenza generata dal runtime si è aperta sopra la scheda del giocatore. La conclusione autorevole ha liberato la richiesta successiva e ripristinato Risorse. La sostituzione del Program ha conservato gli altri destinatari. |
| F · Intervento | Due Dungeon Master hanno operato sulla stessa revisione. Un solo comando concorrente è stato accettato. La sospensione del conduttore ha fermato l’avanzamento fino alla presa in carico del secondo Dungeon Master. |
| G · Riavvio e riconnessione | Due terminazioni del processo hanno conservato 23 attese, una risposta confermata, una sola ricevuta di reveal e la risposta al comando ritentato. La prova dei tiri ha fermato i worker oltre la scadenza e durante la visione. |
| H · Revoca e cambio personaggio | La nuova scheda non ha ereditato il percorso. Le letture di asset e le richieste Range al contenuto nascosto hanno restituito 404. Una concessione indipendente allo stesso file è rimasta utilizzabile. |
| I · Editor e grafo | Composizione, salvataggio, duplicazione, spostamento e diramazione dal browser. I test confrontano gli identificativi e i collegamenti dopo la modifica e proteggono le strutture che l’editor non sa rappresentare. |
| L · Simulazione privata | I partecipanti virtuali hanno percorso scelte e reveal con lo stesso interprete. Un’altra sessione di campagna non ha ricevuto Program, notifiche, tiri o conseguenze di prova. Il comando reale di Ispirazione, ritentato anche dopo averla spesa, ha assegnato un solo beneficio. |

Il banco ha impiegato due Dungeon Master e tre giocatori per le prove di accesso, concorrenza e revoca. I controlli comprendono API, invalidazioni Socket.IO, ripristino delle ricevute, storico, cache della PWA e autorizzazione degli allegati. Per la migrazione sono stati confrontati i dati preesistenti di 72 tabelle, inclusi 180 documenti, 35 pubblicazioni, 33 richieste di tiro, 147 messaggi e due schede. Il video di 87.784.915 byte ripristinato dal volume ha conservato lo stesso SHA-256.

### Tempi misurati

Quattro sessioni autenticate su loopback, server Rust in modalità debug, PostgreSQL 18, Linux e Intel Core Ultra 9 275HX. Ogni misura di consegna comprende l’invalidazione e la lettura HTTP della proiezione risultante. I percentili usano il rango intero successivo.

| Operazione | Campioni | p50 | p95 |
| --- | ---: | ---: | ---: |
| Avvio HTTP | 30 | 20,75 ms | 37,53 ms |
| Avvio fino alla richiesta leggibile dal giocatore | 30 | 29,70 ms | 48,27 ms |
| Risposta HTTP | 30 | 16,75 ms | 35,24 ms |
| Risposta fino all’aggiornamento del monitor del secondo Dungeon Master | 30 | 26,33 ms | 42,46 ms |
| Chiusura del voto fino al blocco successivo | 30 | 25,08 ms | 40,43 ms |
| Reveal fino al contenuto autorizzato | 30 | 33,54 ms | 60,06 ms |
| Riconnessione, sottoscrizione e recupero | 8 | 11,02 ms | 15,43 ms |

Con compilazione e altre verifiche simultanee sullo stesso host, il p95 del monitor è salito a 522 ms e un campione ha superato un secondo. Questi tempi descrivono il banco locale. La latenza sul tavolo dipende anche dalla rete e dal dispositivo.

Ventitré avvii paralleli dopo il primo hanno richiesto 502 ms complessivi. Con 24 istanze, l’RSS del processo è passata da 68.864 a 73.620 KiB. La singola attesa del caso misurato occupava 1.032 byte nella colonna di stato PostgreSQL. Dopo il riavvio, la disponibilità HTTP è arrivata a 224 ms e la proiezione del timer scaduto a 591 ms dall’avvio del processo. È una prova di ripristino con un campione temporale e due arresti forzati.

Per i PF e lo slot di secondo livello, il p95 dal comando alla visualizzazione sul secondo browser è stato rispettivamente 109 e 155 ms su 30 operazioni ciascuno. La regressione Synchronized Live con video H.264/AAC e due browser sullo stesso host ha misurato uno scarto fra frame presentati di 40 ms al p95. [Distribuzioni, condizioni e regressioni](evidenze/v055/misure.json)

### Browser e dispositivi

Il percorso voto → modifica → reveal → ricarica è stato esercitato in Chromium, Firefox 156 su Linux, WebKitGTK 2.54.3 e nel renderer isolato di Grimoria Studio Linux. In modalità app autonoma di Chromium 158, il service worker controllava la pagina. La cache conteneva 24 risorse della shell e zero URL API o corpi contenenti il segreto. La riapertura offline ha mostrato la shell. Al rientro online è tornata la ricevuta.

Sul Lenovo fisico con Android 14 e System WebView 156 sono stati provati tap, tastiera a schermo, risposta testuale e reveal. Le dimensioni iPad sono state verificate in emulazione. Safari su iPad fisico resta da verificare. [Composizione, player, registrazione e dispositivo fisico](evidenze/v055/README.md)

## Narrative Studio

Il Block Editor e il Node Editor modificano lo stesso grafo v1. Il dettaglio privato dell’istanza permette al Dungeon Master di osservare la revisione realmente eseguita e le transizioni dei partecipanti. [Guida a Narrative Studio](narrative-studio.md)
