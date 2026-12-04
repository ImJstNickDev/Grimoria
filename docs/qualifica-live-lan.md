# Qualifica sul tablet Lenovo

Il Lenovo TB-8505F esegue Android 14 con TrebleDroid e Android System WebView 156.0.8078.47. Il viewport applicativo misura 1280 × 740 CSS px in landscape. Il secondo client usa Chromium 158 su Linux, headless, con viewport 1280 × 720. Il server è stato avviato su un indirizzo della LAN Wi-Fi con PostgreSQL ripristinato dal dump v0.5.3 e migrato alla v0.5.4. Il tablet ha ricevuto direttamente tramite HTTP LAN il Program, Socket.IO e il video MP4 H.264/AAC di 90 secondi, 87.784.915 byte, con timecode visibile. ADB ha fornito solo DevTools e la cattura dello schermo. L'app di prova ha mantenuto la normale richiesta di gesto WebView. Il tap per aprire la campagna ha già autorizzato l'avvio di questo video.

La richiesta di pubblicazione ha impiegato 43 ms. Entrambi gli elementi video erano presenti e la strumentazione aveva completato 15 campioni d'orologio per client entro 2.255 ms dalla richiesta di pubblicazione. Questo tempo comprende l'avvio della strumentazione. Le mediane del RTT per il clock sono 27,1 ms sul Lenovo e 16,1 ms su Chromium. Il massimo osservato è rispettivamente 403,1 e 44,3 ms.

I timestamp dal callback `requestVideoFrameCallback` rappresentano il frame inviato al compositore e il relativo tempo di presentazione stimato dal browser. La posizione del filmato compare anche nella cattura del display Lenovo. Per confrontare i client, i timestamp sono trasformati in tempo server con la mediana dell'offset dei cinque RTT più bassi su 15 campioni per client. Il confronto interpola i campioni Chromium ai timestamp Lenovo e scarta intervalli Chromium superiori a 100 ms. Le misure includono la quantizzazione del filmato a 25 fps e l'errore residuo di stima del clock.

| Fase | Campioni accoppiati | Scarto p50 | p95 | p99 | Massimo |
| --- | ---: | ---: | ---: | ---: | ---: |
| Primi 26 s in riproduzione | 645 | 8,6 ms | 110,9 ms | 120,5 ms | 127,5 ms |
| Primi 7 s dopo seek in pausa a 49,5 s e ripresa | 170 | 87,8 ms | 142,7 ms | 151,1 ms | 155,2 ms |

Il primo frame con posizione oltre 100 ms è arrivato sul Lenovo 333,5 ms dopo l'anchor di avvio e su Chromium dopo 228,2 ms. Lo scarto assoluto dalla timeline nei primi 26 secondi sul Lenovo ha p50 66,9 ms e p95 215,1 ms. Lo scarto con segno passa da −204,4 ms mediani tra 1 e 3 secondi a −64,5 ms tra 23 e 26 secondi. Dopo il seek, il primo frame oltre 49,6 s arriva 380,6 ms dopo l'anchor sul Lenovo e 247,7 ms dopo su Chromium. Entrambi i client riportano la riproduzione alla revisione corrente. Il probe non ha osservato errori del media element.

[Cattura del Lenovo al timecode 2,800 s](evidenze/v054/lenovo-live.png). Il banco comprende un tablet Android reale e Chromium headless. Restano fuori dall'evidenza Safari su iPad, PWA installata su Android, latenza acustica e frame osservati tramite un sensore esterno. I dati grezzi restano nel banco di qualifica locale. [Qualifica integrata #428](https://github.com/ImJstNickDev/Grimoria/issues/428)

## Rientro e risorse del tablet

Durante una seconda esecuzione, DevTools ha disconnesso il solo WebView per 4,4 secondi. Il Dungeon Master ha effettuato seek alla posizione 49,5 s durante l'interruzione. Al ripristino, Chromium era già a 52,657 s e il WebView ha ripreso dall'asset autorizzato con un ritardo emulato di 110 ms e una banda emulata di 1,5 MB/s.

Il primo callback di frame del Lenovo dopo il ripristino è arrivato a +2,429 s con un frame a 54,480 s, 735 ms dietro all'anchor. Il `currentTime` del Lenovo ha raggiunto 56,163 s contro 56,188 s su Chromium a +3,488 s. Il WebView ha avuto ulteriori periodi di buffering sotto il limite di banda. Dalla rimozione del limite fino alla fine della misura, i frame sono rimasti entro 350 ms dal tempo autorevole a partire da +10,123 s dal ripristino, su una finestra finale di circa 0,9 s. Il Dungeon Master ha ricevuto lo stato effettivo alla revisione del seek. La prova non include un arresto fisico dell'access point o una perdita di dati a livello firmware.

Una coppia di snapshot `dumpsys meminfo -s` misura processo dell'app di prova e unico renderer WebView dedicato. Dopo l'apertura della campagna e prima della pubblicazione la somma era 311,8 MiB PSS. Dopo l'avvio e sei secondi di riproduzione era 348,0 MiB PSS, con un incremento di 36,2 MiB. Il campione comprende il runtime Android dell'app e la pagina. La misura osserva il PSS dei due processi e non attribuisce tutte le allocazioni hardware del decoder o del sistema al video.

## Ripetere la prova

1. Ripristinare una copia della fixture v0.5.3 con account sintetici, eseguire le migrazioni e avviare Grimoria su un indirizzo LAN con origine HTTP esplicita e un volume media dedicato.
2. Aprire un client Linux e un'app Android di prova con WebView di sistema, JavaScript, DOM Storage e debug DevTools. Aprire la stessa origine LAN. I due client usano destinatari diversi della campagna.
3. Il Dungeon Master carica il video MP4 H.264/AAC con timecode a 25 fps, salva una sequenza e la pubblica ai due giocatori in modalità cinematografica.
4. Appena il video è presente in entrambi i client, raccogliere 15 campioni da `/narrative/clock` con `performance.now()` prima e dopo ogni richiesta. Sottoscrivere `requestVideoFrameCallback` e conservare `expectedDisplayTime`, `mediaTime` e `presentedFrames`.
5. Il Dungeon Master avvia la riproduzione, la mette in pausa dopo circa 27 secondi, effettua seek a 49,5 secondi e riprende. Usare l'anchor della rispettiva revisione per calcolare la posizione attesa. Per il confronto tra client rimuovere i dati a cavallo dei comandi e interpolare soltanto campioni vicini.
6. Durante una seconda riproduzione, emulare l'assenza di rete sul solo WebView tramite DevTools. Il Dungeon Master effettua seek mentre il client Linux continua. Ripristinare la rete del WebView con latenza emulata e confrontare il primo frame dopo il rientro e la successiva convergenza con la posizione corrente.

## Due server e pulizia del volume

Su una copia del database e del volume, due processi Grimoria hanno avviato due worker di pulizia contemporaneamente. Entrambi hanno raggiunto `/health/ready`. La pulizia ha rimosso un file `.media` senza riga corrispondente e un `.part` di quattro ore, mantenendo un `.part` recente e il video con riga confermata nel database. Il confronto dei byte ha verificato l'integrità del video conservato.
