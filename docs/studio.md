# Grimoria Studio v0.1

Studio usa Tauri 2 per avviare il client Svelte servito dall’istanza di Grimoria. La finestra **Connessione** è inclusa nel pacchetto e permette di impostare il server anche senza connettività. Il client web si apre in una seconda finestra e continua a usare le stesse API e la stessa interfaccia del browser.

## Avvio e correzione dell’indirizzo

1. Avviare **Grimoria Studio** e inserire l’origine dell’istanza, per esempio `https://grimoria.example` oppure `http://127.0.0.1:8080` per lo sviluppo locale.
2. Selezionare **Connetti**. Studio verifica `GET /api/v1/status` e la pagina web. Mostra versione e revisione del server e apre il frontend quando l’istanza risponde con il protocollo 1 e serve la pagina Grimoria con il suo modulo JavaScript.
3. Se la verifica fallisce, correggere l’indirizzo nella finestra **Connessione** e selezionare di nuovo **Connetti**. La finestra resta disponibile dalla barra delle applicazioni dopo l’apertura del client. Chiuderla termina Studio.

Studio salva l’ultimo indirizzo verificato nella configurazione dell’utente, nel file `dev.grimoria.studio/server-url`, e lo riprova al prossimo avvio. Se si prova un altro indirizzo e la verifica fallisce, Studio conserva la finestra e l’indirizzo salvato in precedenza. La radice dell’origine deve servire la pagina HTML con il metadato `application-name` impostato a `Grimoria` e il modulo JavaScript dichiarato dalla pagina deve rispondere sulla stessa origine. In presenza di un reindirizzamento del proxy, usare l’origine finale da cui l’API e il client rispondono direttamente.

## Confine nativo

Il launcher usa risorse incluse nel pacchetto e ha una capability Tauri locale con i soli comandi necessari alla connessione, ai metadati e al collaudo. La WebView che apre il client dell’istanza può navigare nella sua origine. Tauri rifiuta i popup e le chiamate IPC native da quella finestra. Il launcher non carica risorse web dall’istanza. Il controllo HTTP segue la fiducia TLS del sistema e rifiuta i reindirizzamenti dell’endpoint di stato.

Questo uso di Tauri dimostra il percorso desktop minimo delle issue [#9](https://github.com/ImJstNickDev/Grimoria/issues/9) e [#10](https://github.com/ImJstNickDev/Grimoria/issues/10). Le verifiche multimediali, OBS, multi-monitor e routing audio della [#8](https://github.com/ImJstNickDev/Grimoria/issues/8) restano necessarie per la scelta del runtime del futuro Studio di regia.

## Pacchetti e verifica

| Piattaforma | Pacchetto x86-64 | Ambiente di build e avvio in CI |
| --- | --- | --- |
| Linux | `Grimoria-Studio-Linux-x86_64.AppImage` | Ubuntu 22.04, GTK 3 e WebKitGTK 4.1. La CI avvia l’AppImage tramite estrazione e Xvfb. Per avviarla dal file manager rendere eseguibile il file. |
| Windows | `Grimoria-Studio-Windows-x86_64.exe` | Windows Server 2025 x64. La CI installa il pacchetto NSIS, poi avvia l’eseguibile installato con Microsoft Edge WebView2. |

Il workflow [desktop.yml](../.github/workflows/desktop.yml) usa un workspace Cargo dedicato con lockfile e Rust `1.98.0`, Tauri CLI `2.13.0` e il client web costruito con il lockfile npm. Il workflow riutilizzabile richiede `version` (SemVer senza prefisso `v`) e `revision` (SHA completo). Le esecuzioni PR e `main` usano `0.1.0-dev` e lo SHA del checkout.

I job di smoke scaricano il pacchetto e il frontend da runner separati. Eseguono il vero launcher e verificano indirizzo invalido, server irraggiungibile, reindirizzamento della pagina e frontend assente anche quando l’API risponde. Controllano versione e revisione di Studio, poi interrogano il DOM renderizzato dal client condiviso e verificano che la sua WebView rifiuti il comando nativo del launcher. Riavviano il pacchetto e verificano la connessione automatica con l’indirizzo salvato. Il server HTTP locale del test restituisce una release sintetica, distinta dalla versione di Studio.

I job caricano `grimoria-studio-linux-x86_64` e `grimoria-studio-windows-x86_64` solo dopo il rispettivo smoke. Ogni artifact include il pacchetto, `SHA256SUMS` e `build.json` con piattaforma, versione, SHA sorgente, nome del pacchetto e SHA-256. I file sono destinati alla pipeline di pubblicazione.

## Sviluppo locale

Dalla radice del monorepo, con le dipendenze native della piattaforma e la toolchain Rust del progetto:

```sh
npm ci
npm run build
cargo build --locked --manifest-path apps/studio/src-tauri/Cargo.toml
```

Il binario di sviluppo si trova in `apps/studio/src-tauri/target/debug/`. Il comando seguente prova l’avvio e il percorso di recupero con WebKitGTK da un display virtuale Linux:

```sh
dbus-run-session -- xvfb-run -a python3 apps/studio/smoke/run.py \
  --platform linux --binary apps/studio/src-tauri/target/debug/grimoria-studio \
  --web apps/web/dist --version 0.1.0-dev --revision locale
```
