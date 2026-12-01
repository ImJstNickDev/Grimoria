# Collaudo integrato del Character Builder

La CI avvia il server compilato e il client web di produzione con un database PostgreSQL 18 dedicato. Chromium attraversa le undici tappe, salva e riprende una bozza senza nome, completa una classe singola senza magia, riprende una bozza multiclasse v0.4 e verifica lignaggio, libro, preparazione e carrello. Il test verifica i limiti delle scelte, l’accesso selettivo alle voci, il ritorno dal Compendium e l’assenza di doppie assegnazioni all’attivazione.

Le prove delle anteprime contano i POST durante la digitazione nel profilo e i tocchi ravvicinati nel carrello. Chromium riceve anche risposte ritardate dopo una nuova scelta, un salvataggio, un cambio di bozza, un cambio dei pack, un occultamento, una riconnessione e la revoca dell’accesso. Una seconda sessione legge la bozza mentre l’anteprima è in corso e provoca un conflitto di revisione.

Sono coperte anche la trascrizione di una scheda con ferite e inventario, la pubblicazione di un oggetto trascritto e l’avanzamento dopo lo sblocco del Dungeon Master. Le chiamate HTTP verificano il filtro del PHB 2014, le modalità di automazione della CA e due conferme concorrenti. La suite prova frecce e dialoghi con tastiera, interazioni touch a `820 × 1180` e `1180 × 820` e apertura delle schede anche a 360 px.

I pack di `fixtures/` contengono nomi, descrizioni e meccaniche di fantasia. `handbooks.json` riunisce due edizioni della stessa famiglia, `supplement.json` usa una fonte 5e che dipende dal pack dei manuali, `homebrew.json` fornisce un background con un oggetto e `atlas.json` contiene lignaggi, incantesimi con diversi criteri di eleggibilità e articoli acquistabili. Il collaudo installa i pack tramite l’API Owner e genera account, inviti e credenziali effimere nell’istanza locale.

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

Puoi impostare `GRIMORIA_BUILDER_TEST_PORT` per usare una porta diversa da 18081 o `GRIMORIA_BUILDER_BROWSER` per indicare un eseguibile Chromium locale. Per raccogliere le schermate, imposta `GRIMORIA_BUILDER_ARTIFACTS` su una cartella fuori dal checkout.

Per ripetere la migrazione reale su un database vuoto, imposta `GRIMORIA_BUILDER_LEGACY_SERVER` sul binario della v0.4.0. Lo script avvia la v0.4.0, salva la bozza con il vecchio contratto e poi migra lo stesso database con il server corrente prima di aprirla in Chromium. La CI prepara lo stesso contenuto della bozza con il server corrente e lascia assente la tappa salvata.

Il [benchmark del Builder](PERFORMANCE.md) misura singole azioni, tempi HTTP e fasi del server con fixture sintetiche o locali private.
