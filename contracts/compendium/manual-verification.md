# Qualifica sintetica dei contratti dei manuali

Il Lantern Atlas e le sue varianti sono pack inventati. Le prove installano release nel catalogo su PostgreSQL, attivano le release in una campagna 2024 e interrogano ricerca e dettagli come giocatore. La qualifica dei manuali reali usa inventari e rapporti riproducibili nel repository locale dei manuali. [Procedura di conversione e copertura](import.md)

| Issue | Prova pubblica |
| --- | --- |
| [#67](https://github.com/ImJstNickDev/Grimoria/issues/67) | Due audit della stessa fonte sintetica producono rapporti identici. Le altre prove distinguono fonte indisponibile, voce non supportata, intervento manuale e traduzione mancante, e impediscono la qualifica con riferimenti irrisolti. |
| [#69](https://github.com/ImJstNickDev/Grimoria/issues/69) | Una classe espone privilegi al primo livello e una concessione di magia al secondo. Specie e background risolvono tratto ed equipaggiamento. L'incantesimo rimanda alla classe nella release attiva. |
| [#70](https://github.com/ImJstNickDev/Grimoria/issues/70) | Una regola rimanda a un oggetto e a una creatura. Dopo il cambio di release, la scheda che ha fissato la revisione precedente può recuperare ancora l'oggetto con le cariche originali. |
| [#71](https://github.com/ImJstNickDev/Grimoria/issues/71) | La creatura trovata in ricerca espone dalla revisione attiva un'azione il cui dettaglio è consultabile. |
| [#72](https://github.com/ImJstNickDev/Grimoria/issues/72) | Una sottoclasse di un supplemento 2014 è consultabile in campagna 2024. La classe di origine e il privilegio della progressione appartengono alla precisa release 2024 dichiarata come dipendenza. |
| [#73](https://github.com/ImJstNickDev/Grimoria/issues/73) | Un'opzione supplementare conserva un prerequisito con riferimento alla classe e una concessione con riferimento al privilegio. |
| [#74](https://github.com/ImJstNickDev/Grimoria/issues/74) | La ricerca restituisce creature omonime con fonti, identificativi, release e blocchi di statistiche distinti. |
| [#75](https://github.com/ImJstNickDev/Grimoria/issues/75) | Una tabella conserva l'ordine delle righe e il riferimento all'oggetto recuperabile nel catalogo. |
| [#76](https://github.com/ImJstNickDev/Grimoria/issues/76) | Una classe rimanda alla progressione del proprio supplemento che, a sua volta, punta a una risorsa della release dichiarata come dipendenza. |
| [#77](https://github.com/ImJstNickDev/Grimoria/issues/77) | Una creatura variante e un lignaggio omonimo conservano benefici o statistiche specifici e il riferimento versionato alla rispettiva voce d'origine. |
| [#78](https://github.com/ImJstNickDev/Grimoria/issues/78) | Un talento supplementare conserva prerequisiti tipizzati di livello e caratteristica, la propria revisione e un riferimento alla revisione esatta della classe richiesta. |

Dalla radice del progetto, eseguire le prove del convertitore e del rapporto con `cargo test --locked -p grimoria-compendium --test import_cli`. Con `DATABASE_URL` configurato per PostgreSQL 18 e un ruolo che può creare i database di test, eseguire gli scenari di campagna con `cargo test --locked -p grimoria-server --test catalog_browse manuals:: -- --ignored`.

## Esito aggregato della qualifica locale

I dieci pack hanno superato la validazione offline con le dipendenze fissate. I conteggi si riferiscono alle voci canoniche confrontate con l’inventario. I pack ausiliari per i riferimenti e il confronto tra stampe sono fuori dal totale.

| Issue e manuale | Voci in inglese | Italiano verificato | Fallback in inglese | Citazioni testuali | Illustrazioni |
| --- | ---: | ---: | ---: | ---: | ---: |
| #69 · Player’s Handbook 2024 | 2.706 | 36 | 2.670 | 14 | 0 |
| #70 · Dungeon Master’s Guide | 2.257 | 0 | 2.257 | 220 | 36 |
| #71 · Monster Manual | 1.479 | 0 | 1.479 | 64 | 0 |
| #72 · Xanathar’s Guide to Everything | 953 | 0 | 953 | 387 | 0 |
| #73 · Tasha’s Cauldron of Everything | 1.109 | 0 | 1.109 | 164 | 6 |
| #74 · Monsters of the Multiverse | 1.090 | 0 | 1.090 | 68 | 4 |
| #75 · The Book of Many Things | 897 | 0 | 897 | 196 | 0 |
| #76 · Eberron: Forge of the Artificer | 621 | 0 | 621 | 9 | 21 |
| #77 · Fizban’s Treasury of Dragons | 954 | 0 | 954 | 333 | 0 |
| #78 · Glory of the Giants | 718 | 0 | 718 | 193 | 0 |
| **Totale** | **12.784** | **36** | **12.748** | **1.648** | **67** |

L’audit bilingue resta incompleto. Il Compendium mostra il testo inglese e la lingua servita quando manca una traduzione italiana allineata alla revisione. I riferimenti tipizzati si risolvono nel catalogo delle release esaminate. Le citazioni testuali conservano i rimandi a fonti esterne o contesti fuori catalogo e i rinvii che introdurrebbero una dipendenza circolare.

La revisione di 44 casi aggiuntivi nel Player’s Handbook 2024 e in Xanathar’s Guide to Everything ha identificato 17 aree con forma, misura e origine sufficienti per compilare i campi del VTT. I 27 casi restanti conservano la descrizione del libro. Fra questi rientrano l’illuminazione, le aree multiple e gli effetti il cui punto d’origine dipende da un’azione successiva.

L’Owner ha installato via HTTP i dieci pacchetti e due ausiliari in PostgreSQL 18. Il confronto con gli ZIP ha verificato 15.394 voci e 12 manifest. La ricerca di campagna ha restituito 12.785 voci con il PHB 2024 attivo, inclusa una voce del pacchetto di confronto. Dal lettore sono state recuperate tutte le 67 immagini, identiche ai byte degli archivi. Le ultime due correzioni di pack sono state ricontrollate su un database nuovo insieme alla loro dipendenza.

Inventari, revisioni delle fonti e rapporti dettagliati sono custoditi nel repository locale dei manuali.

## Qualifica per il Character Builder v0.4

L’insieme di prova privato comprende dieci ZIP aggiornati alla 1.1.0 e due pacchetti ausiliari alla 1.0.0. Due manuali hanno ricevuto dati meccanici aggiuntivi, con 25 revisioni e 11 voci nuove. Negli altri otto ZIP sono cambiati i riferimenti alle dipendenze. La validazione offline ha accettato tutti e dodici i pacchetti. Una seconda generazione a partire dalle fonti ha riprodotto i digest della prima. I dodici archivi della release precedente hanno conservato i digest originali.

La verifica della progressione ha coperto le 12 classi, le 10 specie e i 16 background del manuale base 2024. Ha individuato 11 definizioni di lancio degli incantesimi per classi e sottoclassi e 60 sottoclassi di quattro supplementi collegabili a una classe 2024. Le liste di incantesimi includono le estensioni dei supplementi abilitati.

Il motore ha completato la creazione al primo livello con tutte e tredici le classi del tavolo, compresa quella del supplemento. Tramite l’API sono stati creati due personaggi distinti dal primo livello, portati al settimo e poi all’ottavo scegliendo una seconda classe. Un terzo personaggio ha sostituito un incantesimo preparato durante l’avanzamento. La scheda ha conservato i trucchetti, le altre scelte e lo storico della sostituzione.

Alcune opzioni dei manuali, tra cui parte delle maestrie e dei piani di fabbricazione, conservano il testo da applicare al tavolo. La preparazione giornaliera degli incantesimi e il consumo delle risorse durante la sessione rientrano nella milestone successiva. Il [collaudo pubblico del Builder](../../tests/builder/README.md) riproduce i percorsi applicativi con tre pacchetti sintetici.

## Qualifica per il Character Builder v0.4.1

Il generatore locale dei manuali legge gli inventari delle release precedenti e verifica i digest degli archivi sorgente. Il pacchetto aggiornato conserva gli identificatori di voci e scelte. Incrementa la revisione quando cambiano i dati o la revisione di una destinazione. Il controllo si estende alle catene di riferimenti fra manuali per consentire l’installazione accanto alle release esistenti.

Il controllo degli archivi confronta con le fonti le quattro varianti di un tratto dell’Eladrin, le specialità facoltative dei background precedenti, le scelte d’origine di un background 2024, un kit con tre rami, quantità e monete e le dichiarazioni di una classe con libro. Le fixture sintetiche coprono anche le scelte homebrew. [Collaudo pubblico del Builder](../../tests/builder/README.md)

Per riprodurre la verifica locale, generare l’indice con l’adattatore privato. Verificare con la CLI v0.4.1 ogni ZIP e le sue dipendenze esatte. Su PostgreSQL 18, inizializzare un’istanza di prova con i manuali precedenti, aggiornarla e installare gli ZIP numerati del nuovo indice in ordine di dipendenza. Installare entrambe le versioni del manuale base richieste dall’indice, compreso il PHB 2014 come dipendenza. Verificare che un giocatore con il PHB 2024 attivo veda il PHB 2024 e i supplementi selezionati.

L’Owner installa le nuove release e il Dungeon Master le adotta aggiornando il lock della campagna. Le schede continuano a usare i riferimenti precedenti. Il Dungeon Master può confrontare e migrare ciascuna scheda separatamente. [Aggiornamento a Grimoria v0.4.1](../../docs/deploy.md#aggiornare-alla-v041)


## v0.5.9 · Manuali di Ravenloft

L’installazione di verifica comprende i dodici archivi dell’indice Builder 1.4.0 e due release Ravenloft 1.1.0. *Van Richten’s Guide to Ravenloft* porta 861 voci, *Ravenloft: The Horrors Within* ne porta 1.204. Entrambi i pack offrono il testo inglese con fallback di lingua. Le illustrazioni e la traduzione italiana restano fuori da queste release.

Nel collaudo con PostgreSQL, l’Owner ha importato i due ZIP e il secondo invio ha restituito le medesime release. Il Dungeon Master ha fissato le 14 dipendenze in campagna. La ricerca e il dettaglio hanno restituito il testo autorizzato per il giocatore, mentre le voci riservate sono rimaste accessibili al Dungeon Master. Un lock incompleto e il tentativo di modifica da parte del giocatore sono stati rifiutati. I digest e le prove specifiche rimangono nel repository privato. [Censimento](../../docs/rules-coverage.md) · [Verifica dei due manuali](https://github.com/ImJstNickDev/Grimoria/issues/450) · [Van Richten](https://github.com/ImJstNickDev/Grimoria/issues/451)

## Verifica delle definizioni di magia

Per ciascuna nuova proprietà identifica le revisioni eleggibili nel corpus selezionato. Confronta la definizione con la fonte privata, registra gli obblighi e verifica il comportamento nella piattaforma con quella release. Per costi o tiri documenta sia la scelta annullata sia l’esito consolidato. Per le differenze di edizione conserva ricevute distinte. Per un aggiornamento confronta anche vecchie e nuove istanze attive insieme sulla stessa scheda, in entrambi gli ordini di applicazione. Il rapporto associa release, digest e prove. [Framework](../../docs/rules-coverage.md)
