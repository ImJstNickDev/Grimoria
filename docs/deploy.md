# Deploy di Grimoria

Il Compose usa `ghcr.io/imjstnickdev/grimoria:latest`. Il proxy dell'host raggiunge il servizio `grimoria` sulla porta `8080` attraverso la rete Docker esterna `prod-frontend`. PostgreSQL e il servizio di migrazione usano la rete interna del progetto. PostgreSQL conserva i dati nel volume `postgres-data`.

## Prima installazione

L'immagine pubblicata su GHCR è per Linux amd64 (x86-64). Per compilare l'immagine in locale su una piattaforma per cui sono disponibili le immagini base del Dockerfile, seguire [Build e verifica OCI](#build-e-verifica-oci).

Verificare che il proxy sia collegato alla rete esterna e che possa inoltrare HTTP a `http://grimoria:8080`.

```sh
docker network inspect prod-frontend
```

Dalla cartella che contiene `compose.yaml`, creare un file `.env` privato con `GRIMORIA_DB_PASSWORD`. Per generare il file su una nuova installazione:

```sh
(umask 077 && set -C && password=$(openssl rand -hex 32) &&
  printf 'GRIMORIA_DB_PASSWORD=%s\n' "$password" > .env)
```

Per usare una password già assegnata, inserirla come valore letterale tra apici singoli nel file `.env`. Per rappresentare un apostrofo nella password, scrivere `\'` come in questo esempio per la password `Audit'word`.

```dotenv
GRIMORIA_DB_PASSWORD='Audit\'word'
```

Compose passa il valore letterale a PostgreSQL, al servizio di migrazione e a Grimoria tramite l'ambiente. Il valore di `DATABASE_URL` contiene host, utente e database. La password viaggia in `PGPASSWORD` e non richiede la codifica dei caratteri riservati in una URL.

Per usare un tag stabile o un registro diverso, aggiungere a `.env` il riferimento completo all'immagine desiderata:

```dotenv
GRIMORIA_IMAGE=ghcr.io/imjstnickdev/grimoria:0.1.0
```

```sh
docker compose pull
docker compose up -d --wait
docker compose ps -a
```

Il servizio `migrate` esegue il comando `grimoria-server migrate` quando PostgreSQL è pronto. Il server parte dopo che il comando è terminato con codice 0. La diagnostica è disponibile su `/health/live`, `/health/ready` e `/api/v1/status`. Ripetere `pull` e `up -d --wait` per applicare un aggiornamento dell'immagine selezionata.

## Riavvio

Per riavviare solo il server con lo schema già aggiornato, usare `docker compose restart grimoria`. Per riavviare tutto lo stack, usare `docker compose restart` con un'immagine che include i tentativi di connessione del migratore. Con l'immagine `0.1.0`, o se PostgreSQL impiega più tempo a tornare disponibile, usare `docker compose stop` seguito da `docker compose up -d --wait` per rispettare health check e dipendenze.

Il codice corrente del migratore riprova la connessione per un massimo di 10 secondi se PostgreSQL è temporaneamente indisponibile durante un riavvio. Credenziali errate, database inesistente ed errori nelle migrazioni causano il fallimento del comando. Verificare con `docker compose ps -a` che `db` e `grimoria` siano `healthy` e che `migrate` sia terminato con codice 0.

## Build e verifica OCI

Dalla radice del repository pubblico, con Docker Compose, Bash e `jq` disponibili:

```sh
version=0.0.0-dev
revision=$(git rev-parse HEAD)
docker build --build-arg VERSION="$version" --build-arg REVISION="$revision" -t grimoria:local .
scripts/test-container.sh grimoria:local "$version" "$revision"
```

La build include il bundle web e dichiara origine, versione e commit nelle etichette OCI. Lo smoke test avvia uno stack temporaneo e verifica il bundle, le risposte HTTP, i metadati di versione e le reti Docker. Usa nomi distinti per progetto, volume e rete esterna e rimuove le risorse della prova al termine.
