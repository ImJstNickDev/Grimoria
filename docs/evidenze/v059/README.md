# Qualifica della Declarative Rules Foundation

## Importazione e utilizzo al tavolo

La campagna sintetica Atelier installa il pack v1 attraverso l’API Owner. Il Dungeon Master seleziona la release, un giocatore crea una scheda con la classe Artisan e la attiva dal Builder guidato. Il comando usa la risorsa acquisita, registra il beneficio e restituisce la stessa ricevuta al retry. Un secondo Dungeon Master può consultare lo stato. Gli altri due giocatori della campagna non possono leggere il runtime di quella scheda. Un ulteriore scenario PostgreSQL verifica il costo durante il turno, la fine dell’effetto per equipaggiamento e le proprietà nascoste. [Fixture pubblica](../../../contracts/rules/fixtures/resonance.json) · [Builder, acquisizione e migrazione](../../../crates/server/tests/builder_migration.rs) · [Comandi e turni](../../../crates/server/tests/narrative_program/ability_activation.rs)

La prova privata ha installato dodici ZIP Builder 1.4.0 e i due ZIP Ravenloft 1.1.0 su un clone. Il secondo invio degli archivi ha restituito le medesime release. La ricerca ha rispettato la visibilità del catalogo per Il Dungeon Master, il giocatore e un estraneo alla campagna. Le 17.615 voci di catalogo includono materiale consultivo e revisioni distinte. Il censimento degli obblighi e il registro delle lacune sono disponibili nella dashboard locale. [Metodo e risultati del censimento](../../rules-coverage.md)

## Casi pilota

| Caso | Esito osservato |
| --- | --- |
| ASI | Nel PHB 2024 il pack precedente lasciava superare il limite a 20 e presentava scelte annidate poco leggibili. La revisione aggiornata conserva le distribuzioni +2 e +1/+1, il talento alternativo e le acquisizioni successive per livello di classe. I privilegi 2014 privi di distribuzione la ricevono nella loro progressione. Una scheda già fissata alla vecchia revisione conserva i valori acquisiti. |
| Eladrin | Nel pack MPMM il personaggio mantiene la scelta del Builder e può aggiornarla al riposo lungo accompagnato da Trance. Il test privato ha esercitato tutte e quattro le stagioni, i livelli 2 e 3, due competenze temporanee, rinnovo, mantenimento, avanzamento, riavvio e rilettura. |
| Fey Step | Il costo viene addebitato una volta e usa la stessa risorsa visibile in scheda. Nel turno del personaggio consuma anche l’azione bonus. L’effetto stagionale compare dal livello previsto. Il tavolo stabilisce posizione, bersagli, CD e risultati dei dadi. Nel caso estivo Il Dungeon Master ha registrato il danno con il comando PF. |
| Bladesong | Il collaudo ha esercitato la definizione Tasha acquisita tramite il Mago compatibile 2024. Un riferimento consultivo nel wrapper della sottoclasse richiedeva una concessione effettiva. La prova ha verificato CA, movimento, vantaggio ad Acrobazia, contributo alla concentrazione, consumo, recupero, termine dopo attacco a due mani ed equipaggiamento. Il riavvio ha conservato l’identità dell’effetto e il residuo in round. |
| Effetti preesistenti | Sui PHB 2014 e 2024 il test HTTP con quattro ZIP confronta Scudo (+5 CA) e Passo Veloce (+10 piedi di cammino) dalla 1.3.0 alla 1.4.0. Rileva un solo contributo con entrambe le revisioni attive, verifica la provenienza dopo la prima rimozione e ripristina la statistica di partenza dopo la seconda. Il riavvio conserva l’effetto e il retry riusa la ricevuta. La prova sintetica copre anche l’ordine inverso. La migrazione autorizzata mediante anteprima cambia il valore di un effetto sintetico da +3 a +7, conservando identità e singola istanza. |

Per la progressione originale del Mago 2014, la valutazione sui medesimi ZIP ha verificato l’assenza del privilegio al livello 1 e la concessione di Bladesong Tasha revisione 4 al livello 2, con due utilizzi e recupero dichiarato al riposo lungo. In campagna il pack Tasha dipende dal PHB 2024. Il lock completo applica la policy del tavolo ed esclude il PHB 2014 dalla creazione guidata. La prova HTTP ha verificato questa esclusione, il rifiuto di un lock incompleto e il rifiuto dell’attivazione sulla scheda priva di concessione. Il percorso di acquisizione e recupero provato integralmente in campagna usa il Mago 2024 al livello 3. [Policy delle edizioni](../../compendium.md)

Le facoltà di lancio, le reazioni prima del danno, la concentrazione completa e le conseguenze stagionali che richiedono ulteriori primitive conservano le proprie voci di backlog. Per i casi completi e i riferimenti puntuali usare i rapporti privati fissati agli indici dei pack. [Epic del corpus](https://github.com/ImJstNickDev/Grimoria/issues/387)

## Aggiornamento dalla v0.5.8

La prova locale ha aperto una copia del database popolato con l’immagine ufficiale v0.5.8 e un volume media copiato. Prima dell’aggiornamento Il Dungeon Master ha avviato un incontro lasciando in sospeso l’iniziativa. La migrazione ha conservato conteggio e impronta delle 92 tabelle preesistenti. Dopo due avvii del candidato sono stati completati l’iniziativa, il turno, il conteggio dell’effetto e il retry del comando precedente. Le proiezioni di due schede, PF, inventario e runtime sono risultate identiche alla baseline al termine dello scenario. Il test ha verificato i contenuti e le letture Range di tre media, i riferimenti degli otto run narrativi presenti nel database e la leggibilità dello storico. Il backup conteneva tre schede, tre esemplari di inventario, due offerte e quindici riferimenti al catalogo. I flussi di riposo sono stati esercitati su una campagna dedicata. [Procedura di aggiornamento](../../deploy.md#aggiornare-alla-v059)

## Superfici e tempi

Chromium ha esercitato ASI, scheda, riposo e attivazione nei viewport da telefono e tablet. Sul Lenovo TB-8505F fisico in landscape a 1280 × 800, WebView 156 ha aperto Risorse e la conferma di Bladesong tramite touch. Il comando si è abilitato dopo l’attestazione dell’azione bonus. La stessa unità ha caricato la dashboard dei 14 pack, aperto la tastiera Android e filtrato le voci di Ravenloft. Le prove su viewport emulati restano distinte da quelle fisiche. Il confronto non include Safari su iPad.

Le prove comparative hanno usato due browser collegati alla stessa campagna, build debug, database nuovi e due ripetizioni in ordine inverso. Ciascuna serie comprende due riscaldamenti e 30 operazioni. Nella seconda coppia la risposta HTTP p95 per un aggiornamento PF è stata 43,2 ms sulla v0.5.8 e 23,4 ms sulla v0.5.9. Per lo slot è stata 30,6 e 31,2 ms. La prima coppia ha mostrato una variabilità più ampia durante altro lavoro sulla macchina. È incluso anche il campione v0.5.8 da 710,1 ms p95. Nessuna serie ha prodotto riletture della proiezione Combat per queste operazioni. [Tutte le distribuzioni misurate](misure.json) · [Harness realtime](../../../tests/runtime/run-realtime-qualification.sh)

Il banco Combat ha ripristinato due copie dello stesso database con 60 oggetti sulla scheda osservata. Due personaggi hanno giocato incontri da 6, 24 e 90 partecipanti. Per ogni dimensione ha misurato 15 cambi turno ordinari, uno con scadenza, cinque applicazioni di effetto e una riconnessione. Con 24 partecipanti il p95 del comando turno è passato da 25,3 a 33,2 ms e quello del frame sul secondo Dungeon Master è rimasto a 83,1 ms. Con 90 partecipanti i p95 HTTP sono stati 122,5 e 41,4 ms. Nei due run il client ha mantenuto aperto il dettaglio della scheda senza rileggere inventario, runtime o richiesta d’iniziativa durante i turni. Le distribuzioni documentano anche la variabilità della macchina di sviluppo. [Harness Combat](../../../tests/runtime/combat-timing.mjs) · [Misure per dimensione](misure.json)

Il microbenchmark ottimizzato ha misurato p95 di 47 ns per classificare un oggetto, 2.313 ns per il predicato su 32 oggetti e 4 ns per la formula del privilegio sintetico. Le distribuzioni derivano da 31 campioni di 5.000 valutazioni sulla stessa macchina. Il collaudo privato sulla build debug ha misurato 2.887 ms dal comando di attivazione al rendering Chromium, 1.113 ms per il termine contestuale e 1.416 ms per equipaggiamento con rilettura. L’attivazione di Fey Step con rilettura ha richiesto 388 ms al livello 1 e 669 ms in combattimento al livello 3. I tempi dei singoli casi privati sono osservazioni su quella configurazione.

```sh
cargo run --locked --release -p grimoria-compendium --example measure_rules
cargo test --locked --workspace
cargo test --locked --workspace -- --ignored
python -B -m unittest discover -s scripts/tests
npm test
npm run check
npm run build
```

Per le prove con `--ignored` usare `DATABASE_URL` verso un PostgreSQL di collaudo abilitato alla creazione di database temporanei. Gli indici del corpus, le definizioni derivate e gli screenshot di contenuto privato restano nel repository locale dei manuali.
