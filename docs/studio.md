# Grimoria Studio

Studio usa Electron 45.5.0 per avviare il client Svelte servito dall’istanza di Grimoria. La finestra **Connessione** è inclusa nel pacchetto e permette di impostare il server anche senza connettività. Studio mostra una sola finestra alla volta. Il client web continua a usare le stesse API e la stessa interfaccia del browser.

## Avvio e correzione dell’indirizzo

1. Avviare **Grimoria Studio** e inserire l’origine dell’istanza, per esempio `https://grimoria.example` oppure `http://127.0.0.1:8080` per lo sviluppo locale.
2. Selezionare **Connetti**. Studio verifica `GET /api/v1/status` e la pagina web. Apre il frontend quando l’istanza risponde con il protocollo 1 e serve la pagina Grimoria con il suo modulo JavaScript.
3. Per modificare l’indirizzo dal client, scegliere **Studio → Cambia server…** oppure premere `Ctrl+,`. Se la verifica fallisce, correggere l’indirizzo e riprovare. **Torna al client**, `Esc` e la chiusura di **Connessione** riportano all’ultimo client aperto e annullano l’eventuale verifica in corso.

Nella finestra **Connessione**, premere `Ctrl++` o `Ctrl+=` per ingrandire, `Ctrl+−` per ridurre e `Ctrl+0` per tornare al 100%. Funzionano anche i tasti del tastierino numerico. Con `Tab` si raggiungono l’indirizzo, le azioni e il selettore **Tema**. Lo zoom si applica alla finestra locale.

Dopo l’avvio del client, Studio salva l’indirizzo verificato e lo riprova al successivo avvio. Un secondo avvio con lo stesso profilo ripristina la finestra attiva anche se è minimizzata. Chiudendo il client, o chiudendo **Connessione** prima di una connessione riuscita, si esce da Studio.

Con un server v0.2, accedere con lo stesso account usato nel browser. Su una nuova istanza, l’amministratore genera il token sul server e può usarlo anche dalla schermata iniziale aperta in Studio. Per il server del gruppo usare l’origine HTTPS configurata sul proxy. [Primo accesso e inviti](deploy.md#primo-accesso-e-inviti)

La radice dell’origine deve servire la pagina HTML con il metadato `application-name` impostato a `Grimoria` e il modulo JavaScript dichiarato dalla pagina deve rispondere sulla stessa origine. In presenza di un reindirizzamento del proxy, usare l’origine finale da cui l’API e il client rispondono direttamente. Se il server non risponde al riavvio, Studio mostra **Connessione** con l’errore e permette di riprovare.

## Profili

Studio usa il file `server-url` nella directory `dev.grimoria.studio` del profilo applicativo predefinito. Il parametro `--user-data-dir=/percorso/al/profilo` seleziona un’altra directory per quel file, i dati di sessione Chromium e il lock del processo. Due profili distinti possono essere aperti insieme. Per i test Linux, usare anche una `HOME` temporanea e directory `XDG_CONFIG_HOME`, `XDG_CACHE_HOME`, `XDG_DATA_HOME`, `XDG_STATE_HOME` e `XDG_RUNTIME_DIR` dedicate.

Il selettore **Tema** della finestra **Connessione** offre **Shadowfell** e **Celestia** anche offline. Shadowfell è il valore iniziale. La scelta si conserva nel profilo di Studio selezionato e viene applicata all’apertura del launcher. Il client dell’istanza legge le preferenze del proprio sito e il launcher usa una densità compatta. [Design system Arcane Editorial](design-system.md)

## Confine nativo

Il launcher usa una partizione persistente dedicata e carica soltanto le risorse locali consentite del pacchetto, compresi fogli di stile e font. Il suo preload espone la lettura delle informazioni di Studio, la connessione e l’annullamento. Il processo principale accetta questi comandi solo dalla pagina del launcher e dal suo frame principale. Il client dell’istanza usa una finestra Chromium con sandbox e isolamento del contesto, senza preload né Node.js. Il token `GrimoriaStudio/<versione>`, aggiunto allo user agent della sessione del client, permette all’interfaccia condivisa di evitare gli inviti all’installazione PWA e alla riapertura offline. La finestra blocca i popup e limita la navigazione principale all’origine configurata. Il controllo HTTP usa la rete di Chromium, rifiuta i redirect e usa lo stesso parser della risposta di stato del client Svelte.

Il pacchetto include il launcher introdotto nelle issue [#9](https://github.com/ImJstNickDev/Grimoria/issues/9) e [#10](https://github.com/ImJstNickDev/Grimoria/issues/10). Può aprire le stesse campagne del client web, con i controlli assegnati al proprio ruolo. La [prova multimediale](prova-studio.md) documenta la scelta di Electron e il collaudo delle uscite audio, del video e dell’overlay. Le funzioni di regia avanzata seguono la roadmap.

## Pacchetti e verifica

Per una versione pubblicata, scegliere il pacchetto della piattaforma dalla relativa [release GitHub](https://github.com/ImJstNickDev/Grimoria/releases). Su Windows eseguire l’installer. Su Linux rendere eseguibile l’AppImage prima di avviarla.

| Piattaforma | Pacchetto x86-64 | Ambiente di build e avvio in CI |
| --- | --- | --- |
| Linux | `Grimoria-Studio-Linux-x86_64.AppImage` | Ubuntu 22.04 e Xvfb. La CI avvia il file AppImage in modalità di estrazione ed esecuzione, con un ambiente utente temporaneo e un `PATH` senza `unshare`. |
| Windows | `Grimoria-Studio-Windows-x86_64.exe` | Windows Server 2025 x64. La CI installa il pacchetto NSIS, poi avvia l’eseguibile installato con il Chromium incluso nel pacchetto. |

Su Linux l’AppImage richiede che il sistema consenta i namespace utente a Chromium per attivare la sandbox. Il comando `unshare` è facoltativo e può servire per una verifica di base con `unshare -Ur true`. Le distribuzioni con restrizioni specifiche, tra cui Ubuntu 24.04 con AppArmor, richiedono una qualifica separata. [Note di rilascio di Ubuntu 24.04](https://documentation.ubuntu.com/release-notes/24.04/#unprivileged-user-namespace-restrictions)

Il workflow [desktop.yml](../.github/workflows/desktop.yml) usa Node `24.20.0`, Electron `45.5.0`, electron-builder `26.18.0` e due lockfile npm. Studio include JavaScript generato durante il build dal pacchetto TypeScript condiviso `@grimoria/protocol`. Il workflow riutilizzabile richiede `version` (SemVer senza prefisso `v`) e `revision` (SHA completo). Le esecuzioni PR e `main` usano `0.4.0-dev` e lo SHA del checkout.

I job di smoke scaricano il pacchetto e il frontend da runner separati. Verificano gli errori d’indirizzo, rete, redirect e frontend, il cambio server, il ritorno al client durante una verifica e la presenza di una sola finestra visibile. Controllano il DOM del client anche dopo un reload con service worker attivo e verificano l’isolamento del client. Chiudono Studio con un handler `beforeunload` attivo, verificano la connessione automatica al riavvio e provano due profili espliciti in parallelo e in sequenza. Il server HTTP locale del test restituisce una release sintetica, distinta dalla versione di Studio.

Il job Windows ripete il primo avvio su tre profili vuoti. Ogni avvio richiede che il service worker controlli la prima finestra del client. La fixture HTTP accoda fino a 128 connessioni per assorbire le richieste simultanee del renderer e del service worker. Lo smoke serve i file originali del frontend, compresi i digest di integrità usati dal precache. L’artefatto `studio-smoke-diagnostics-windows` raccoglie i NetLog di Chromium, i log di processo e la traccia HTTP con orario, porta del client e completamento delle risposte. Per raccogliere gli stessi log da una verifica locale aggiungere `--diagnostics percorso` e, per ripetere l’avvio a freddo, `--cold-runs N`.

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
  --config apps/studio/build-version.json --version 0.4.0-dev --revision "$revision"
npm --prefix apps/studio run package -- --linux
dbus-run-session -- xvfb-run -a python3 apps/studio/smoke/run.py \
  --platform linux --directory apps/studio/dist --web apps/web/dist \
  --version 0.4.0-dev --revision "$revision"
```
