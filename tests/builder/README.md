# Collaudo integrato del Character Builder

La CI avvia il server compilato e il client web di produzione con PostgreSQL 18. Chromium percorre le dodici tappe di base, sceglie il livello prima della classe e verifica che Lignaggio e Sottoclasse aggiungano una tappa quando sono applicabili. Completa un personaggio senza magia e un incantatore con lignaggio, sottoclasse, libro e preparazione. Riprende una bozza multiclasse senza tappa salvata, controlla lo sblocco al livello della classe e verifica che gli oggetti e le monete vengano assegnati una sola volta.

Le prove coprono il salvataggio senza nome e il cambio della sola tappa, annullamento, scarto, errori di salvataggio, ritorno dal Compendium e ripristino del focus. Chromium verifica che due ritratti autorizzati conservino gli stessi elementi, URL e dimensioni anche senza cache. Controlla dialoghi e anteprime delle card, la selezione semantica di stili, lingue, stagioni e Maestrie delle armi e i gettoni ✦ con i nomi A, B e C accessibili dopo il salvataggio. Le prove di equipaggiamento trattengono una risposta mentre si sceglie un kit e verificano che i pannelli restino aperti durante la valutazione, si possano chiudere singolarmente e mostrino un riepilogo. Verificano anche prezzi, quantità e lotti. Nel profilo controllano l’errore di Età senza spostare i campi e il salvataggio del Markdown originale. Le viste si esercitano da tastiera e con touch a `360 × 800`, `820 × 1180` e `1180 × 820`. La griglia di origine è misurata anche a `1920 × 1080` e `2560 × 1440`.

Le prove ripercorrono la trascrizione di una scheda ferita, la pubblicazione di un oggetto trascritto e il passaggio al livello successivo dopo che Il Dungeon Master lo sblocca. Le prove HTTP includono il filtro del PHB 2014, le modalità di automazione della CA e due conferme concorrenti.

Le prove delle anteprime contano i POST durante la digitazione nel profilo e i tocchi ravvicinati nel carrello. Chromium riceve anche risposte ritardate dopo una nuova scelta, un salvataggio, un cambio di bozza, un cambio dei pack, un occultamento, una riconnessione e la revoca dell’accesso. Una seconda sessione legge la bozza mentre l’anteprima è in corso e provoca un conflitto di revisione.

Il collaudo Character First riusa una scheda guidata e una trascritta con quattro sessioni Chromium indipendenti. Verifica che il giocatore apra subito la propria scheda, che entrambi i Dungeon Master ricevano una correzione dei PF e che il giocatore escluso non riceva lo storico privato. Verifica anche due correzioni concorrenti, il retry dello stesso comando, il rientro dopo la disconnessione, la chiusura della sessione e la revoca dell’accesso.

I pack di `fixtures/` contengono nomi, descrizioni e meccaniche di fantasia. `handbooks.json`, `supplement.json` e `homebrew.json` coprono più edizioni, dipendenze e provenienze. `atlas.json` aggiunge lignaggi, incantesimi con diversi criteri di eleggibilità e articoli acquistabili. `estuary.json` aggiunge sottoclassi con soglie diverse, un background moderno con aumenti annidati e uno legacy. `coast.json` aggiunge lingue condivise tra due gruppi, quattro stagioni, stili di combattimento e Maestrie d’arma. Il pacchetto ZIP `bank.zip` contiene due ritratti WebP geometrici, un background 2024 senza aumenti e articoli con prezzi molto grandi o frazionari. Il collaudo installa i pack tramite l’API Owner e genera account e inviti effimeri.

## Esecuzione locale

Dalla radice del clone, prepara un **database PostgreSQL vuoto dedicato ai test** e imposta `DATABASE_URL` su quel database. Per ripetere il collaudo, usa un nuovo database vuoto. Il server viene fermato automaticamente al termine.

```bash
cargo build --locked -p grimoria-server --bin grimoria-server
npm ci
npm run build
npm ci --prefix tests/builder
npm exec --prefix tests/builder -- playwright-core install --only-shell chromium
bash tests/builder/run.sh
```

Puoi impostare `GRIMORIA_BUILDER_TEST_PORT` per usare una porta diversa da 18081 o `GRIMORIA_BUILDER_BROWSER` per indicare un eseguibile Chromium locale. Per conservare le schermate e il log del server, imposta `GRIMORIA_BUILDER_ARTIFACTS` e `GRIMORIA_BUILDER_SERVER_LOG` su una cartella e un file fuori dal checkout.

### Migrazione dalle release pubblicate

Per ripetere la migrazione completa, usa i binari `/usr/local/bin/grimoria-server` e le directory `/opt/grimoria/web` estratti dalle immagini OCI pubblicate. PostgreSQL deve partire da un database vuoto dedicato. Conserva i digest delle immagini usate e il log del collaudo.

```bash
GRIMORIA_BUILDER_LEGACY_SERVER=/percorso/v040/grimoria-server \
GRIMORIA_BUILDER_LEGACY_WEB_DIR=/percorso/v040/web \
GRIMORIA_BUILDER_V041_SERVER=/percorso/v041/grimoria-server \
GRIMORIA_BUILDER_V041_WEB_DIR=/percorso/v041/web \
GRIMORIA_BUILDER_V042_SERVER=/percorso/v042/grimoria-server \
GRIMORIA_BUILDER_V042_WEB_DIR=/percorso/v042/web \
bash tests/builder/run.sh
```

Lo script salva con v0.4.0 una bozza senza tappa, poi salva con v0.4.1 bozze in Classe, Background, Punti ferita, Incantesimi, Equipaggiamento e Profilo e attiva una scheda con valori narrativi. Con v0.4.2 salva una bozza con aumenti parziali e Backstory in Markdown. Migra lo stesso database con il server corrente e riapre bozze e scheda in Chromium. Senza binari pubblicati, la CI riproduce il formato senza tappa e quello senza gettoni A, B e C con il server corrente.

Per il confronto visivo, acquisisci le schermate della release di partenza e della candidata con lo stesso Chromium e le stesse viewport. Apri le immagini a dimensione leggibile e confronta la prima schermata, il corpo dopo lo scorrimento, la disposizione dei dettagli e la posizione delle azioni. Registra eventuali difetti e ripeti le schermate coinvolte dopo la correzione.

Il [benchmark del Builder](PERFORMANCE.md) misura singole azioni, tempi HTTP e fasi del server con fixture sintetiche o locali private.
