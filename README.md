# Grimoria

Grimoria è una piattaforma self-hosted per preparare e dirigere campagne di Dungeons & Dragons. I giocatori partecipano dal tablet. Il Dungeon Master prepara mappe, audio, presentazioni e rivelazioni e decide cosa pubblicare durante la sessione. Il progetto è nella fase iniziale di sviluppo.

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
cargo run --locked -p grimoria-server -- migrate
GRIMORIA_BIND=127.0.0.1:8080 cargo run --locked -p grimoria-server -- serve
```

Aprire [Grimoria in locale](http://127.0.0.1:8080). La schermata mostra la versione restituita dall’istanza. Il server serve il bundle da `apps/web/dist`. Il percorso è configurabile con `GRIMORIA_WEB_DIR`. Il controllo `/health/live` indica che il processo risponde. `/health/ready` verifica anche che PostgreSQL sia raggiungibile e che lo schema sia aggiornato.

La migrazione applicata è consultabile con `SELECT version, success FROM public._sqlx_migrations ORDER BY version;`.

## Verificare una modifica

```sh
cargo test --workspace --locked
npm run check
npm test
npm run build
```

I test d’integrazione dello storage richiedono un ruolo PostgreSQL di collaudo con permesso di creare database. Impostare `DATABASE_URL` per quel ruolo ed eseguire `cargo test --locked -p grimoria-storage --test postgres -- --ignored`.

## Progetto

- [Specifiche di sviluppo](docs/README.md): architettura, Compendium, Character Builder e sessione di gioco.
- [Milestone](https://github.com/ImJstNickDev/Grimoria/milestones): obiettivi e issue assegnate a ciascuna versione.
- [Installazione con Docker Compose](docs/deploy.md) e prova dell’immagine OCI.
- [Grimoria Studio per Windows e Linux](docs/studio.md) e istruzioni di avvio e collaudo.
- [Sviluppo, release e deploy](docs/sviluppo-e-release.md): flusso issue → PR → `main`, release immutabili, distribuzione desktop e immagini Docker.

Il repository pubblico raccoglie il sistema e il formato dei Content Pack. I test usano fixture sintetiche. I materiali dei manuali e i relativi mapping sono gestiti in un repository Git locale indipendente.
