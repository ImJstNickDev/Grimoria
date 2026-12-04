# Qualifica di Inventory & Economy

## Inventario al tavolo

La campagna di prova usa due Dungeon Master e tre giocatori con ruoli, personaggi e autorizzazioni distinti. La scheda più popolata contiene oltre cento istanze. Le immagini mostrano dati sintetici.

| Percorso | Evidenza |
| --- | --- |
| Borsa, armi, beni e sintonia | [Desktop 1440 × 900](inventario-1440.webp) · [Tablet portrait emulato](inventario-820.webp) |
| Uso da tablet fisico | [Lenovo TB-8505F, gestione della Borsa](lenovo-borsa.webp) |
| Trasferimento di monete | [Denominazioni, destinatario e saldo prima di confermare](trasferimento-verifica.webp) |
| Trasferimento di beni e raccolta | [Offerta ricevuta](offerta.webp) · [Deposito accessibile](deposito.webp) |
| Identificazione selettiva | [Vista del giocatore](oggetto-sconosciuto.webp) · [Proprietà del Dungeon Master](proprieta-dm.webp) |
| Il forziere | [Conseguenza in Narrative Studio](editor-ricompensa.webp) · [Inventario dopo sei esecuzioni distinte](ricompensa-ricevuta.webp) |

La verifica responsive ha coperto 1920 × 1080, 1440 × 900, 1280 × 800, 1180 × 820, 820 × 1180, 360 × 800 e 320 × 700, con Shadowfell, Celestia e le due densità. La prova fisica ha esercitato apertura, input numerico e tastiera virtuale su Lenovo TB-8505F con Android 14 e WebView 156. I viewport iPad sono emulati.

## Misure sul secondo Dungeon Master

Server con PostgreSQL 18, due sessioni indipendenti sullo stesso host Linux. Un client invia il comando HTTP. Chromium riceve l'invalidazione tramite Socket.IO, rilegge la proiezione autorizzata e aggiorna la scheda aperta. Il tempo finale arriva al primo callback di animazione dopo la comparsa della nuova revisione nel DOM. Questa misura comprende il rendering dell'applicazione fino a quel callback. La scansione fisica del display e la latenza su una LAN diversa restano fuori dalla misura.

| Dal comando alla vista del secondo Dungeon Master | Prove | p50 | p95 |
| --- | ---: | ---: | ---: |
| Equipaggia o disequipaggia | 8 | 138 ms | 200 ms |
| Usa consumabile | 8 | 130 ms | 162 ms |
| Spendi o recupera cariche | 8 | 137 ms | 164 ms |
| Trasferisci valuta | 8 | 142 ms | 163 ms |
| Rivela o revoca una proprietà | 8 | 144 ms | 221 ms |
| Accetta un'offerta | 8 | 150 ms | 432 ms |
| Raccogli dal deposito | 8 | 184 ms | 223 ms |
| Risposta al tiro fisico fino alla ricompensa visibile | 6 | 224 ms | 374 ms |
| Riconnessione fino al ritorno all'Inventario | 5 | 183 ms | 207 ms |

I percentili usano il rango intero superiore. Con otto osservazioni il p95 è il massimo osservato. Per ripetere la misura, aprire la stessa scheda popolata in due sessioni autorizzate, abilitare la diagnostica temporale del server e correlare ciascuna risposta con l'identità di comando e la nuova revisione visibile. Eseguire un solo comando per volta. Per le ricompense, registrare il totale della prova fisica e attendere la comparsa di anello e valuta. Per il rientro, interrompere e ripristinare il collegamento tenendo aperta la sottotab. [Tempi HTTP, commit, consegna e rendering in millisecondi](misure.json)

## Persistenza e privacy

La prova di aggiornamento parte dall'immagine ufficiale v0.5.6 e da una copia di database e media. Le 78 tabelle preesistenti hanno conservato conteggi e impronte delle righe sulle colonne originarie. Le migrazioni successive aggiungono schema e ricevute. Dopo le operazioni HTTP, un secondo backup ripristinato su un terzo database ha conservato i conteggi e le impronte di tutte le 85 tabelle. Verificati anche i tre asset, inclusa lettura completa e Range di un video di 87.784.915 byte, quattro esecuzioni narrative accessibili e lo storico.

Le prove di autorizzazione hanno esercitato inventari, conoscenze individuali, depositi nascosti, offerte, storico, notifiche e revoca della membership attraverso le API. Le prove PostgreSQL coprono concorrenza sulla raccolta, trasferimenti, revisione obsoleta e retry. Nel forziere, due totali fisici distinti portano all'anello con 50 MO e all'indizio. La simulazione mantiene entrambi i saldi reali invariati. Il retry dopo un errore sull'accredito conserva l'unico anello già assegnato. [Guida operativa](../../inventory-economy.md) · [Matrice delle regole](../../../contracts/rules/README.md)
