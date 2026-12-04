# Grimoria

Grimoria è una piattaforma self-hosted per preparare e dirigere campagne di Dungeons & Dragons. I giocatori entrano dal browser o dalla PWA sui tablet. Il Dungeon Master gestisce campagne, sessioni, rivelazioni e allegati riservati. L’Owner installa i manuali nel Compendium e il Dungeon Master sceglie le release disponibili per ogni campagna.

La tab **Scheda** apre il personaggio attivo del giocatore. Da **Tutti i personaggi** si accede anche alle bozze, al Character Builder e alla trascrizione. La scheda privata riunisce Generale, Risorse, Magia, Inventario e Profilo. Il giocatore e i Dungeon Master autorizzati possono consultare le fonti dei valori, gestire le riserve e registrare PF e tiri contro morte. Il proprietario sceglie quali informazioni di identità condividere con gli altri personaggi. [Character Runtime](docs/session-cycle-v05.md) · [Compendium e Character Builder](docs/compendium.md)

## Avviare il progetto in locale

Dal clone del repository servono la versione di Node.js in `.node-version`, Rust tramite `rustup` e un database PostgreSQL dedicato a Grimoria. La compilazione usa i lockfile del repository.

```sh
npm ci
npm run build
cargo build --workspace --locked
```

Impostare `DATABASE_URL` con l’indirizzo del database locale. Questo esempio usa il ruolo `grimoria` con autenticazione PostgreSQL già configurata.

```sh
export DATABASE_URL=postgresql://grimoria@127.0.0.1:5432/grimoria
export GRIMORIA_PUBLIC_ORIGIN=http://127.0.0.1:8080
cargo run --locked -p grimoria-server -- migrate
cargo run --locked -p grimoria-server -- setup-token
GRIMORIA_BIND=127.0.0.1:8080 cargo run --locked -p grimoria-server -- serve
```

Aprire [Grimoria in locale](http://127.0.0.1:8080) e usare il token per creare il primo account Owner. Su un database già inizializzato basta avviare il server e accedere con il proprio account. Per pubblicare un’istanza usare [HTTPS e Docker Compose](docs/deploy.md).

Il server serve il bundle da `apps/web/dist`. Il percorso è configurabile con `GRIMORIA_WEB_DIR`. Il controllo `/health/live` indica che il processo risponde. `/health/ready` verifica anche che PostgreSQL sia raggiungibile e che lo schema sia aggiornato. Lo storico è consultabile con `SELECT version, success FROM public._sqlx_migrations ORDER BY version;`.

## Verificare una modifica

```sh
cargo test --workspace --locked
npm run check
npm test
npm run build
```

I test d’integrazione di storage e server richiedono un’istanza PostgreSQL isolata e un ruolo di collaudo con permesso di creare database. Impostare `DATABASE_URL` per quel ruolo ed eseguire `cargo test --workspace --locked -- --ignored`, come fa la CI.

La CI verifica anche il trasporto Socket.IO con il client ufficiale, un server Grimoria in loopback e un database PostgreSQL separato. [Workflow CI](.github/workflows/ci.yml)

## Progetto

- [Specifiche di sviluppo](docs/README.md) per architettura, Compendium, Character Builder e sessione di gioco.
- [Milestone](https://github.com/ImJstNickDev/Grimoria/milestones) con gli obiettivi e le issue di ciascuna versione.
- [Installazione con Docker Compose](docs/deploy.md) e prova dell’immagine OCI.
- [Grimoria Studio per Windows e Linux](docs/studio.md) e istruzioni di avvio e collaudo.
- [Sviluppo, release e deploy](docs/sviluppo-e-release.md) per il flusso issue → PR → `main`, le release immutabili e la distribuzione desktop e Docker.

Il repository pubblico raccoglie il sistema e il formato dei Content Pack. I test usano fixture sintetiche. I materiali dei manuali e i relativi mapping sono gestiti in un repository Git locale indipendente.
