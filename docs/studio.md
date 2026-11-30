# Grimoria Studio v0.1

Studio usa Electron 45.5.0 per avviare il client Svelte servito dall’istanza di Grimoria. La finestra **Connessione** è inclusa nel pacchetto e permette di impostare il server anche senza connettività. Il client web si apre in una seconda finestra e continua a usare le stesse API e la stessa interfaccia del browser.

## Avvio e correzione dell’indirizzo

1. Avviare **Grimoria Studio** e inserire l’origine dell’istanza, per esempio `https://grimoria.example` oppure `http://127.0.0.1:8080` per lo sviluppo locale.
2. Selezionare **Connetti**. Studio verifica `GET /api/v1/status` e la pagina web. Mostra versione e revisione del server e apre il frontend quando l’istanza risponde con il protocollo 1 e serve la pagina Grimoria con il suo modulo JavaScript.
3. Se la verifica fallisce, correggere l’indirizzo nella finestra **Connessione** e selezionare di nuovo **Connetti**. La finestra resta disponibile dalla barra delle applicazioni dopo l’apertura del client. Chiuderla termina Studio.

Dopo che il client web segnala di essersi avviato, Studio salva l’indirizzo verificato nella configurazione dell’utente, nel file `dev.grimoria.studio/server-url`, e lo riprova al prossimo avvio. Se si prova un altro indirizzo e la verifica fallisce, Studio conserva la finestra e l’indirizzo salvato in precedenza. La radice dell’origine deve servire la pagina HTML con il metadato `application-name` impostato a `Grimoria` e il modulo JavaScript dichiarato dalla pagina deve rispondere sulla stessa origine. In presenza di un reindirizzamento del proxy, usare l’origine finale da cui l’API e il client rispondono direttamente.

## Confine nativo

Il launcher carica solo tre risorse locali del pacchetto. Il suo preload espone la lettura delle informazioni di Studio e la connessione. Il processo principale accetta entrambi i comandi solo dalla pagina del launcher e dal suo frame principale. Il client dell’istanza usa una seconda finestra Chromium con sandbox e isolamento del contesto, senza preload né Node.js. La finestra blocca i popup e limita la navigazione principale all’origine configurata. Il controllo HTTP usa la rete di Chromium, rifiuta i redirect e usa lo stesso parser della risposta di stato del client Svelte.

Questo pacchetto contiene il percorso minimo delle issue [#9](https://github.com/ImJstNickDev/Grimoria/issues/9) e [#10](https://github.com/ImJstNickDev/Grimoria/issues/10). La [prova multimediale](prova-studio.md) documenta la scelta di Electron e il collaudo delle uscite audio, del video e dell’overlay. Le funzioni di regia seguono la roadmap.

## Pacchetti e verifica

Per una versione pubblicata, scegliere il pacchetto della piattaforma dalla relativa [release GitHub](https://github.com/ImJstNickDev/Grimoria/releases). Su Windows eseguire l’installer. Su Linux rendere eseguibile l’AppImage prima di avviarla.

| Piattaforma | Pacchetto x86-64 | Ambiente di build e avvio in CI |
| --- | --- | --- |
| Linux | `Grimoria-Studio-Linux-x86_64.AppImage` | Ubuntu 22.04 e Xvfb. La CI avvia il file AppImage in modalità di estrazione ed esecuzione, con un ambiente utente temporaneo e un `PATH` senza `unshare`. |
| Windows | `Grimoria-Studio-Windows-x86_64.exe` | Windows Server 2025 x64. La CI installa il pacchetto NSIS, poi avvia l’eseguibile installato con il Chromium incluso nel pacchetto. |

Su Linux l’AppImage richiede che il sistema consenta i namespace utente a Chromium per attivare la sandbox. Il comando `unshare` è facoltativo e può servire per una verifica di base con `unshare -Ur true`. Le distribuzioni con restrizioni specifiche, tra cui Ubuntu 24.04 con AppArmor, richiedono una qualifica separata. [Note di rilascio di Ubuntu 24.04](https://documentation.ubuntu.com/release-notes/24.04/#unprivileged-user-namespace-restrictions)

Il workflow [desktop.yml](../.github/workflows/desktop.yml) usa Node `24.20.0`, Electron `45.5.0`, electron-builder `26.18.0` e due lockfile npm. Studio include JavaScript generato durante il build dal pacchetto TypeScript condiviso `@grimoria/protocol`. Il workflow riutilizzabile richiede `version` (SemVer senza prefisso `v`) e `revision` (SHA completo). Le esecuzioni PR e `main` usano `0.1.0-dev` e lo SHA del checkout.

I job di smoke scaricano il pacchetto e il frontend da runner separati. Eseguono il vero launcher e verificano indirizzo invalido, server irraggiungibile, reindirizzamento della pagina e frontend assente anche quando l’API risponde e mancato avvio con un modulo JavaScript vuoto. Controllano versione e revisione di Studio, poi interrogano il DOM renderizzato dal client condiviso e verificano che la finestra del client non esponga né l’API del launcher né Node.js e blocchi i popup. Chiudono il launcher con un handler `beforeunload` attivo nella pagina del server, verificano l’uscita di Studio e riavviano il pacchetto per verificare la connessione automatica con l’indirizzo salvato. Il server HTTP locale del test restituisce una release sintetica, distinta dalla versione di Studio.

I job caricano `grimoria-studio-linux-x86_64` e `grimoria-studio-windows-x86_64` solo dopo il rispettivo smoke. Ogni artifact include il pacchetto, `SHA256SUMS` e `build.json` con piattaforma, versione, SHA sorgente, nome del pacchetto e SHA-256. I file sono destinati alla pipeline di pubblicazione.

## Sviluppo locale

Dalla radice del monorepo, con Node `24.20.0`:

```sh
npm ci
npm run build
npm ci --prefix apps/studio
npm --prefix apps/studio start
```

Per impacchettare Studio ed eseguire lo smoke su Linux con Xvfb:

```sh
revision="$(git rev-parse HEAD)"
python3 apps/studio/smoke/artifact.py configure \
  --config apps/studio/build-version.json --version 0.1.0-dev --revision "$revision"
npm --prefix apps/studio run package -- --linux
dbus-run-session -- xvfb-run -a python3 apps/studio/smoke/run.py \
  --platform linux --directory apps/studio/dist --web apps/web/dist \
  --version 0.1.0-dev --revision "$revision"
```
