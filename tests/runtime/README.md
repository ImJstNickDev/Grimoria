# Qualifica locale di Character Runtime

I percorsi usano l'istanza Web e le API effettive. I personaggi, gli account e i contenuti del Compendium provengono dalle fixture sintetiche del Builder. Il browser usa la stessa dipendenza Playwright degli altri percorsi end to end.

## Preparare la baseline

1. Avviare PostgreSQL dedicato e l'immagine pubblicata di Grimoria v0.5.0 su loopback. Il digest OCI della release è `sha256:b8951b360d73dbe72bee87f2e629995d9432065e7040de17d03021c24149f7a1`.
2. Impostare `GRIMORIA_PUBLIC_ORIGIN` sull'origin locale, `GRIMORIA_QA_OUT` su una directory locale protetta e `GRIMORIA_BUILDER_TEST_TOKEN` sul token iniziale dell'istanza. Installare le dipendenze in `tests/builder` oppure passare `GRIMORIA_PLAYWRIGHT` con il percorso di `playwright-core/index.mjs`. Impostare `GRIMORIA_QA_CHROMIUM` se si usa un Chromium di sistema.
3. Eseguire `node tests/runtime/checkpoint-fixture.mjs seed` e `node tests/runtime/checkpoint-caster.mjs`. La prima invocazione crea un personaggio multiclasse trascritto, un personaggio guidato, due giocatori e due Dungeon Master. La seconda aggiunge un'incantatrice guidata con slot derivati e incantesimi versionati.
4. Esportare un dump di PostgreSQL prima di migrare. Conservare il dump e i file locali di configurazione fuori da pacchetti di evidenze e repository pubblici.

## Eseguire la candidata

Ripristinare una copia della baseline, applicare `grimoria-server migrate` e avviare il server della candidata con il client compilato. Impostare `GRIMORIA_PUBLIC_ORIGIN` per quella copia e mantenere la directory delle evidenze della baseline.

| Comando | Evidenza |
| --- | --- |
| `node tests/runtime/checkpoint-fixture.mjs verify` | Identità della scheda, revisione, fonti, saldi, storico e visibilità per due giocatori e due Dungeon Master. |
| `node tests/runtime/checkpoint-browser.mjs candidate` | Cinque sottotab, temi, densità, navigazione da tastiera, cicli sticky, screenshot e consultazione degli incantesimi senza consumo. |
| `node tests/runtime/checkpoint-pwa.mjs candidate` | Service worker, cache senza API private, accesso offline al guscio, rientro e sessioni WebSocket separate. |
| `GRIMORIA_QA_DISPOSABLE=1 node tests/runtime/checkpoint-commands.mjs` | Operazioni via API, concorrenza e replay, permessi, Ispirazione, PF, tiri contro morte, archiviazione e revoca. |
| `GRIMORIA_QA_DISPOSABLE=1 node tests/runtime/gameplay-policy.mjs` | Talenti facoltativi del 2014, permessi di campagna, deroghe individuali e revoca. |
| `GRIMORIA_QA_DISPOSABLE=1 node tests/runtime/checkpoint-dialogs.mjs` | Dialoghi reali di PF, morte e Ispirazione, con verifica dei saldi su due client. |
| `node tests/runtime/checkpoint-spells.mjs` | Descrizione versionata, conferma di consumo e recupero dalla finestra del livello. |
| `node tests/runtime/checkpoint-transcription.mjs` | Da un database vuoto con token di configurazione di prova, trascrizione guidata dalla UI con gradi espliciti e verifica dei modificatori. |
| `node tests/runtime/checkpoint-studio.mjs linux percorso.AppImage candidate` | Accesso da Electron, lettura della scheda e navigazione reale dello stesso client sulla build di test. |

Il percorso dei comandi modifica account, sessioni e personaggi sintetici. Eseguirlo su un clone dedicato e ripetibile. La qualifica Studio Linux usa un profilo effimero e Xvfb. La prova Windows nativa segue il workflow `desktop.yml`. I test dei viewport touch in browser documentano l'emulazione e sono distinti dalla verifica su dispositivi fisici.

### Talenti facoltativi del 2014

Nel turno di qualifica del browser, usare la candidata con l’API della politica di campagna sulla copia sintetica della baseline. Impostare `GRIMORIA_PUBLIC_ORIGIN`, `GRIMORIA_QA_OUT` e, se necessario, `GRIMORIA_PLAYWRIGHT` e `GRIMORIA_QA_CHROMIUM` come per `checkpoint-browser.mjs`. Eseguire `GRIMORIA_QA_DISPOSABLE=1 node tests/runtime/gameplay-policy.mjs`.

La prova usa le richieste effettive `GET` e `PUT` a `/game/policy` e a `/game/characters/{character}/policy`. Controlla l’omissione del campo nelle deroghe e il valore disattivato quando la risposta della campagna omette il campo. Verifica anche il rifiuto delle letture da parte del giocatore. Per il rientro della UI dopo una revoca, Playwright simula un `403` di lettura dopo il salvataggio. La prova ripristina le impostazioni sintetiche al termine.

Da v0.5.10 la qualifica del consumo degli slot si svolge nel percorso [Lancio, risultati fisici e concentrazione](#lancio-risultati-fisici-e-concentrazione). Il comando `checkpoint-spells.mjs` riproduce il dialogo storico fino a v0.5.9.

## Qualifica integrata di Rest & Recovery

Avviare il server dal tag `v0.5.1` su un database sintetico vuoto. Con le stesse variabili descritte per la baseline, eseguire `GRIMORIA_QA_BASELINE_RELEASE=0.5.1 node tests/runtime/checkpoint-fixture.mjs seed`. La scheda trascritta parte con PF, slot e riserve di Dadi Vita parzialmente consumati. Esportare il database e ripristinarlo in una copia dedicata prima di migrare alla candidata.

Con la candidata avviata e `GRIMORIA_QA_OUT` puntato alla cartella che contiene la fixture generata, eseguire in ordine:

```sh
node tests/runtime/checkpoint-fixture.mjs verify
GRIMORIA_QA_DISPOSABLE=1 node tests/runtime/rest-recovery.mjs
```

Il test apre quattro sessioni Chromium indipendenti a 1280 × 800, 820 × 1180, 1180 × 820 e 390 × 844. Verifica navigazione, riposi e riapertura delle scelte, effetti con ricalcolo e aggiornamento realtime, modifica e revoca delle illustrazioni. I PNG e il risultato JSON vengono salvati in `rest-recovery-web`.

## Qualifica realtime di Narrative Foundation

Preparare e ripristinare in PostgreSQL una copia sintetica della v0.5.2 con due giocatori, due Dungeon Master e almeno una scheda guidata. Si può usare il file `migration-v050.json` prodotto da `checkpoint-fixture.mjs seed` sul server v0.5.2. Applicare le migrazioni della candidata alla copia e avviarla su loopback.

```sh
export GRIMORIA_PUBLIC_ORIGIN=http://127.0.0.1:18553
export GRIMORIA_QA_OUT=/percorso/locale/evidenze
export GRIMORIA_NARRATIVE_FIXTURE="$GRIMORIA_QA_OUT/migration-v050.json"
node tests/runtime/narrative-realtime.mjs
```

La prova aggiunge un osservatore escluso, pubblica documenti, gestisce ricevute e richieste di tiro e crea messaggi in una conversazione privata. Usa Socket.IO reale e rilegge soltanto le proiezioni autorizzate. Il rapporto `narrative-realtime.json` separa l'arrivo dell'invalidazione dalla disponibilità della vista HTTP. Include riconnessione e paginazione su 144 elementi sintetici per lista. Il valore predefinito è 30 misure dopo due riscaldamenti. Usare una copia ripristinata a ogni esecuzione.

Per confrontare i percorsi PF e slot eseguire `run-realtime-qualification.sh` (con l'argomento `slot` per gli slot) sia con il binario e il client OCI v0.5.2 sia con la candidata. Usare la stessa macchina, browser, configurazione di rete e un database vuoto distinto per ogni misura.

### Percorso narrativo A–E in Chromium

Il test usa una copia locale dedicata della fixture di migrazione con due Dungeon Master e i tre giocatori sintetici del porto. Crea documenti e richieste nel database di prova, carica la carta e conserva la pubblicazione di Ada per le verifiche di riconnessione. Eseguire contro la build Web compilata e il trasporto Socket.IO avviato sulla stessa origine.

```sh
GRIMORIA_PUBLIC_ORIGIN=http://127.0.0.1:18551 \
GRIMORIA_QA_OUT=/percorso/evidenze-con-migration-v050.json \
GRIMORIA_QA_CHROMIUM=/usr/bin/chromium \
node tests/runtime/narrative-browser.mjs
```

La sottocartella `visual` contiene otto schermate e `esito.json`. Includono il telefono a 360×800, la Libreria popolata e una conversazione con due Dungeon Master. Le verifiche coprono pubblico e allegati, sostituzione per destinatario, CD segreta, ricezione e lettura distinte, risposta fisica, coda delle richieste, sostituzione di Forced Live e ritorno alla scheda dopo la riconnessione.

## Qualifica delle sequenze Live

Ripristinare su loopback una fixture v0.5.3 con le identità sintetiche del porto e la relativa scheda in `migration-v050.json`. Applicare le migrazioni e abilitare lo storage privato dei video. In `GRIMORIA_QA_OUT` conservare il JSON della fixture e un video sintetico MP4 H.264/AAC 1280 × 720, 25 fps e 90 secondi con timecode visibile, denominato `timecode.mp4`. È possibile indicare il file con `GRIMORIA_QA_VIDEO`.

Eseguire in ordine `node tests/runtime/synchronized-live.mjs` e `node tests/runtime/live-recovery.mjs` con le variabili del banco Chromium. La prima prova prepara e pubblica la sequenza, confronta i frame restituiti dal browser con la timeline e salva screenshot e campioni. La seconda usa una decisione autoplay simulata e il throttling di rete CDP per verificare lo sblocco, il buffering reale, il recupero e la coda cinematografica.
## Qualifica delle esperienze interattive

Ripristinare la fixture sintetica dalla v0.5.4, copiarne il file `migration-v050.json` in `GRIMORIA_QA_OUT` e usare un’origine di loopback dedicata. Lanciare `node tests/runtime/narrative-engine.mjs` per misurare l’avvio, il voto, il reveal e la riconnessione su Socket.IO. `node tests/runtime/narrative-editor.mjs` compone l’esperienza in Chromium e verifica anche la simulazione isolata.

Su una seconda copia migrata, con porta libera e `GRIMORIA_TEST_SERVER` impostato al binario, `node tests/runtime/narrative-restart.mjs` avvia il proprio server, accoda 24 istanze, interrompe due volte il processo e verifica stato e retry. `GRIMORIA_QA_DISPOSABLE=1 node tests/runtime/narrative-consequence.mjs` verifica la concessione e la spesa reali dell’Ispirazione sul personaggio sintetico.

## Equivalenza fra Blocchi e Nodi

Su una copia locale dedicata con il file della fixture in `GRIMORIA_QA_OUT`, eseguire `GRIMORIA_QA_DISPOSABLE=1 node tests/runtime/narrative-studio.mjs` con le stesse impostazioni Chromium. Il test crea *Porta magica* da un modello, confronta le proprietà nei due editor e salva il layout dopo sei cambi di modalità. Due simulazioni sul server ricevono gli stessi totali fisici. Le asserzioni confrontano identificatori, uscite percorse, risposte, variabili ed effetti per partecipante.

## Inventario ed economia

Su una copia migrata v0.5.6 con sessione attiva e la fixture sintetica in `GRIMORIA_QA_OUT`, eseguire `GRIMORIA_QA_DISPOSABLE=1 node tests/runtime/inventory-journey.mjs` con le stesse impostazioni Chromium. Il Dungeon Master assegna tre esemplari e ne offre due. Il destinatario apre la notifica recuperabile dall'Inventario, verifica e accetta. Il test confronta quantità su entrambe le schede, ripete il comando, controlla il contenuto della proiezione e accredita una moneta durante la disconnessione. Al rientro verifica sottotab e saldo visibile. [Rapporto e misure per operazione](../../docs/evidenze/v057/README.md)

## Combat & Encounters · v0.5.8

Eseguire `node tests/runtime/combat-journey.mjs` su una copia locale dedicata con una sessione aperta, una sequenza multimediale in Libreria e tre personaggi attivi. Impostare `GRIMORIA_COMBAT_QA_ACCOUNTS` sul file privato dei cinque account sintetici, con le chiavi `dm`, `secondDm`, `a`, `b` ed `excluded`. Ogni account indica `token`, `campaign`, `character` e `name`. Il percorso salva screenshot e riepilogo in `GRIMORIA_QA_OUT`. Conservare il file con i token fuori dal repository.

Per le misure di conduzione, usare una copia separata della campagna, con il server avviato con `GRIMORIA_RUNTIME_TIMING=1`. Impostare `GRIMORIA_QA_DISPOSABLE=1`, `GRIMORIA_QA_ORIGIN` sull’origine di loopback, `GRIMORIA_QA_CLIENTS` sullo stesso formato degli account, `GRIMORIA_QA_SERVER_LOG` sul log del server e `GRIMORIA_QA_REPORT` sul file di risultati. Eseguire `node tests/runtime/combat-timing.mjs`. Il banco popola un inventario, apre incontri con 6, 24 e 90 partecipanti e li conclude. Per il confronto fra versioni usare lo script `run-realtime-qualification.sh` su database distinti e con lo stesso numero di campioni. [Risultati e condizioni della prova](../../docs/evidenze/v058/README.md)

## Lancio, risultati fisici e concentrazione

Su un’istanza locale usa il token di configurazione iniziale e una directory di evidenze dedicata. L’indice sintetico di Magia usa una release di prova separata e lascia disponibili le fixture delle migrazioni precedenti.

```sh
export GRIMORIA_PUBLIC_ORIGIN=http://127.0.0.1:18602
export GRIMORIA_QA_OUT=/percorso/locale/evidenze
export GRIMORIA_QA_MAGIC_FIXTURE=1
node tests/runtime/checkpoint-fixture.mjs seed
node tests/runtime/checkpoint-caster.mjs
node tests/runtime/magic-conditions.mjs
node tests/runtime/magic-long-cast.mjs
```

La prova segue il lancio guidato in Chromium, riprende la bozza dopo il rientro e confronta i saldi con la proiezione del server. Il secondo Dungeon Master è già collegato quando il giocatore conferma. La prova misura il tempo dalla richiesta di conferma all’evento WebSocket e alla comparsa della notifica. Il riepilogo del secondo Dungeon Master rimane aperto fino all’aggiornamento automatico con il risultato fisico, mentre i PF restano invariati. La prova verifica anche applicazione degli effetti dal riepilogo, concentrazione e rimozione selettiva dei suoi effetti, reazione preventiva e conservazione dei permessi. I PNG restano in `GRIMORIA_QA_OUT/magic-screens`.

La prova del rituale interrompe un primo lancio e riapre il secondo dal registro dopo la riconnessione. Verifica che il completamento richieda l’attestazione, che il rituale preservi i saldi e che la concentrazione rimanga associata allo stesso lancio.
