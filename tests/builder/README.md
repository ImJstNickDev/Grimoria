# Collaudo integrato del Character Builder

La CI avvia il server compilato e il client web di produzione con un database PostgreSQL 18 dedicato. Chromium percorre creazione guidata, riapertura della bozza, attivazione, sblocco da parte del Dungeon Master e avanzamento con una nuova acquisizione e una sostituzione. Verifica anche la conferma di una trascrizione già compilata e il salvataggio nel Compendium di un oggetto trascritto. Le chiamate HTTP verificano il filtro del PHB 2014, la ricostruzione multiclasse di livello 7, le modalità di automazione della CA, la conservazione dello stato trascritto e due conferme concorrenti. Il test apre le schede anche a 820 e 360 px con input touch.

I tre file in `fixtures/` contengono nomi, descrizioni e meccaniche di fantasia. `handbooks.json` riunisce due fonti della stessa famiglia con edizioni diverse. `supplement.json` usa una fonte 5e e una dipendenza verso il pack dei manuali. `homebrew.json` fornisce un background con un oggetto originale. Il collaudo installa i tre pack tramite l’API Owner e genera account, inviti e credenziali effimere nell’istanza locale.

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
