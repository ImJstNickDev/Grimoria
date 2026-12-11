# Qualifica Magic & Conditions

## Verifica delle issue sul candidato

Le prove sulle fonti e le ricevute HTTP dei pack rimangono nel workspace privato. La qualifica integrata usa quattordici archivi a digest fissato. Il gate richiede l’infrastruttura funzionale e i comportamenti abilitati qualificati. Il censimento incrementale e il rapporto riproducibile fanno parte della consegna. La #457 conserva il completamento del censimento nella Development Pool.

| Requisito | Implementazione | Prova | Esito e limite residuo |
| --- | --- | --- | --- |
| [#99](https://github.com/ImJstNickDev/Grimoria/issues/99) · Bersagli, risultati fisici e autorità sui PF | Il lancio associa bersagli autorizzati o descritti al riepilogo privato. Il comando PF conserva l’identità della conseguenza. | Due Dungeon Master e tre giocatori verificano visibilità, risultato dichiarato, applicazione autorizzata e storico. | Il candidato passa. Le circostanze spaziali sono attestate al tavolo. |
| [#100](https://github.com/ImJstNickDev/Grimoria/issues/100) · Lancio, costi e upcast | Anteprima priva di mutazioni e conferma con costo della modalità e del livello selezionati. | Sessioni HTTP con annullamento, retry e saldo, slot ordinari, Patto, rituali, trucchetto, concessioni, cariche e scaling. | Il candidato passa per i percorsi verificati. Le singole eccezioni delle fonti sono nel tracker. |
| [#103](https://github.com/ImJstNickDev/Grimoria/issues/103) · Effetti e condizioni operative | Effetti con dipendenze, termini e ricalcolo dei contributi, durate in Combat e residui sospesi. | Confronto delle due edizioni, applicazione e revoca selettive, persistenza, tiri di fine turno, concentrazione e privacy. | I casi verificati passano. Il tracker conserva gli effetti di fonte ancora senza adattatore o prova. |
| [#384](https://github.com/ImJstNickDev/Grimoria/issues/384) · Componenti, focus, materiali e metamagia | Requisiti e costi derivano da fonti acquisite, riserve, turno e inventario. La metamagia modifica l’anteprima e il costo. | Suite PostgreSQL sintetica e casi HTTP con più fonti, focus Homebrew, componenti a prezzo e consumabili, slot di Patto ed eccezioni. | I casi verificati passano. La scelta del repertorio vincolata alle scuole di due sottoclassi 2014 resta censita in [#468](https://github.com/ImJstNickDev/Grimoria/issues/468). |
| [#385](https://github.com/ImJstNickDev/Grimoria/issues/385) · Concentrazione e tiri fisici | Sostituzione dopo la conferma, richieste correlate al danno e termine selettivo degli effetti dipendenti. | Casi di immunità, PF temporanei, eventi distinti, correzione, risposta tardiva, privacy e richiesta pendente al riavvio. | Il candidato passa per i percorsi qualificati. Le creature con progressione richiedono [#466](https://github.com/ImJstNickDev/Grimoria/issues/466). |
| [#420](https://github.com/ImJstNickDev/Grimoria/issues/420) · Esaurimento 2014 e 2024 | Livello, causa, modificatori e recupero dipendono dalla revisione applicata. | Verifiche HTTP e PostgreSQL con più livelli, cibo e acqua, cause separate, riposo, ritorno in vita e retry. | Il candidato passa per le due fonti verificate. Le circostanze ambientali restano attestate al tavolo. |
| [#454](https://github.com/ImJstNickDev/Grimoria/issues/454) · Reazione prima dei PF | Apertura di un’intenzione correlata. Dopo la risposta, Combat contabilizza una reazione e PF applica il danno residuo. | Monaco 2024 acquisito dal Builder, riduzione con tiro fisico, rinuncia, risposta concorrente, retry, riavvio e revoca. | Il candidato passa. Il Dungeon Master può continuare a registrare direttamente il danno finale già deciso. |
| Censimento incrementale · [#457](https://github.com/ImJstNickDev/Grimoria/issues/457) | Censimento per obbligo e revisione, screening integrativo, raccordo individuale del registro storico e inventario dei lotti residui. | Riesame delle 487 sezioni residue di Van Richten e verifiche analoghe sugli altri pack. Due generazioni confrontano la stabilità del rapporto e la perdita di una prova. | Il censimento sistematico prosegue nella Development Pool. I denominatori meccanici del dominio e del corpus rimangono indeterminati. |
| [#458](https://github.com/ImJstNickDev/Grimoria/issues/458) · Dashboard offline | Il rapporto verificato alimenta viste progressive, filtri, confronto e dettagli delle evidenze. | Fixture sintetiche, navigazione da fotografia privata, prove renderizzate e misure del file locale. | Le prove del candidato riguardano il documento HTML privato e le fixture pubblicabili. |
| [#459](https://github.com/ImJstNickDev/Grimoria/issues/459) · Qualifica integrata | Qualifiche funzionali, verifica dei comportamenti abilitati e ripristino dalla v0.5.9 con PostgreSQL e media. | I digest dei pack collegano le prove ai dati installati. Il ripristino verifica le impronte delle 92 tabelle e le proiezioni di una campagna. | La pubblicazione e le verifiche di provenienza seguono il gate di release. |

### Confronto delle fotografie

| Metrica | v0.5.9 pubblicata | Candidato Z8 precedente | Candidato Z8 riesaminato |
| --- | ---: | ---: | ---: |
| Archivi | 14 | 14 | 14 |
| Voci inventariate | 17.615 | 17.691 | 17.691 |
| Voci strutturate | 8.707 | 8.849 | 8.849 |
| Voci riesaminate, incluse le consultive | 6 | 6.750 | 8.303 |
| Voci da riesaminare | 17.609 | 10.941 | 9.388 |
| Obblighi censiti | 22 | 14.847 | 15.742 |
| Obblighi applicabili censiti | 21 | 14.846 | 15.741 |
| L0 / L1 / L2 / L3 / L4 | 10 / 5 / 0 / 5 / 2 | 11.086 / 3.700 / 0 / 55 / 6 | 11.981 / 3.696 / 0 / 59 / 6 |
| Registro storico, raccordi parziali / fuori perimetro del raccordo / da raccordare | 6 / 0 / 45 | 41 / 10 / 0 | 41 / 10 / 0 |

Gli 895 nuovi obblighi ampliano il censimento sullo stesso lock. Tutti gli obblighi già censiti conservano la propria identità e almeno il livello precedente. Quattro passano da L1 a L3 grazie alle prove rinnovate sui pack Z8 per ASI, Bladesong, Fey Step e Trance. Le due generazioni indipendenti restituiscono lo stesso rapporto, la stessa dashboard privata e lo stesso risultato dei controlli sulla perdita di una prova L4. I denominatori meccanici di Magia e Condizioni e del corpus complessivo restano indeterminati. [Aggregato del candidato riesaminato](../../../contracts/rules/coverage-v0510.aggregate.json)

### Correzioni dei contributi degli oggetti

La piattaforma interpreta le revisioni qualificate delle definizioni con una correzione in lettura. Il lock Z8, i riferimenti salvati e i digest degli archivi rimangono validi. I Bracers of Defense richiedono sintonia e uso senza armatura né scudo. La Bloodrage Greataxe usa metà dei PF massimi effettivi come soglia. I Bracers of Archery richiedono sintonia ed equipaggiamento e conferiscono competenza e danno aggiuntivo agli archi corti e lunghi.

L’Arrow-Catching Shield conserva il bonus da scudo ordinario. La protezione contestuale e la deviazione del bersaglio si risolvono al tavolo. Defender, il gruppo Dragon Scale Mail e i modelli generici di armatura e scudo restano consultabili. È possibile disequipaggiare un modello già presente in una scheda storica. Le varianti concrete mantengono le proprie definizioni. L’aura della Rod of Alertness, l’orbita della Ioun Stone of Protection, lo scudo della Platinum Scarf, gli impianti dei Teeth of Dahlver-Nar e i contributi del bastone soggetti alle proprietà residue rimangono decisioni contestuali. Le modalità di lancio già qualificate degli oggetti conservano regole, risorse e requisiti. [Obblighi residui #467](https://github.com/ImJstNickDev/Grimoria/issues/467)

## Aggiornamento dalla distribuzione ufficiale

Il collaudo ha avviato la v0.5.9 ufficiale e salvato database PostgreSQL, volume media e risposte HTTP di una campagna popolata. L’immagine di partenza aveva digest `sha256:48ffbed1ceacfd4d703c56c8e7d07a847dc323238f878e0c6b89edf9c800bd5f`. L’ultimo ripristino indipendente ha raggiunto la migrazione 0070 con il candidato `05865cf`, compresi i risultati di lancio correlati ai PF, i tiri fisici e le protezioni dai proiettili. Il binario di prova ha digest `sha256:ceed03df93a9e251065228f20a8a75144bbf5b995a68e43744ad45829453a24d`.

Dopo l’aggiornamento il confronto di tutte le colonne originarie delle 92 tabelle ha restituito le medesime impronte. Nove letture HTTP coincidono con la v0.5.9. Le altre due, relative all’Inventario, aggiungono soltanto tre campi di idoneità alla sintonia. Il confronto include scheda, PF, inventario e runtime per due personaggi, più storico, archivio narrativo e media. La lettura parziale via HTTP e il digest del volume hanno verificato i file. Questa prova riguarda il database popolato usato per il collaudo. [Procedura di aggiornamento](../../deploy.md)

## Uso al tavolo

Due Dungeon Master e tre giocatori hanno esercitato la consultazione e il lancio con account distinti. Annullando prima della conferma gli slot sono rimasti intatti. Conferma e retry hanno restituito il medesimo consumo. Il risultato fisico ha aggiornato il riepilogo privato, lasciando al Dungeon Master l’applicazione delle conseguenze. La prova del rituale ha verificato un controincantesimo durante il lancio prolungato, il tiro salvezza concordato e la fine della concentrazione. Il selettore ha escluso il lancio privo delle componenti osservabili richieste.

In una campagna di prova con due Dungeon Master e tre giocatori, il processo server è stato riavviato mentre erano pendenti un tiro ambientale di concentrazione e un’offerta di reazione a un danno. I client riaperti hanno ritrovato le richieste autorizzate con le stesse revisioni. Due risposte concorrenti con lo stesso identificativo hanno restituito la medesima ricevuta, con una sola spesa della reazione e un solo danno residuo. I due giocatori estranei all’evento erano esclusi. La sostituzione della sessione ha invalidato una nuova offerta. Un ulteriore test PostgreSQL verifica che il cambio sessione rimuova dalla coda RTDungeon anche l’avviso di concentrazione ormai scaduto, lasciando consultabile il tiro nello storico. [Test di concentrazione](../../../crates/server/tests/game_hp/concentration.rs)

Tre prove HTTP sul candidato `a944dd3` hanno usato gli archivi verificati dei PHB 2014 e 2024. Il Monaco 2024 acquisisce dal Builder il privilegio di reazione in revisione 5. Con un risultato fisico di 5 sul d10, il danno scende da 21 a 10. Durante l’attesa i PF restano invariati. La risposta ripetuta dopo il riavvio conserva una sola spesa e applicazione. La rinuncia applica il danno originario. Un cambio di revisione o sessione rende inutilizzabile l’offerta precedente. Le condizioni di Esaurimento in revisione 1 sono verificate per entrambe le edizioni. Nel 2014 il massimo PF e il riposo seguono il livello e l’attestazione di cibo e acqua, anche per un effetto già applicato quando il lock passa al PHB 2024. Nel 2024 il riposo e la ripresa del respiro rispettano i livelli attribuiti alle singole cause. Il ritorno in vita recupera un livello disponibile in entrambe le edizioni. I digest e le ricevute delle fonti sono conservati nel workspace privato.

Il pack sintetico Glasswork passa dall’import del catalogo, dal lock di campagna e dal Builder guidato. Il lancio usa la stessa build sia per il focus creato dal pack sia per gli incantesimi con formule fisiche. Le prove PostgreSQL verificano inoltre il rifiuto di un identificatore di concessione contraffatto, la distinzione tra due acquisizioni ripetute e la spesa differita del materiale perfino nella sessione successiva. [Pack sintetico](../../../contracts/rules/fixtures/glasswork.json) · [Test di lancio](../../../crates/server/tests/game_rest/magic_casting.rs)

Nel corpus privato K2, sedici casi HTTP hanno esercitato il catalogo effettivo e la rilettura dopo il riavvio. Comprendono le due capacità di preparazione 2014 di Mago e Chierico, la riserva di patto, il lancio da oggetto, il rituale dal libro, il materiale con valore, le reazioni e il lancio con componenti non osservabili. Le evidenze identificano i digest degli archivi e del binario per ogni esecuzione. Sul candidato M hanno superato la verifica 18 casi di lancio, inclusa la scelta fra concessioni ripetute. Le suite private hanno verificato sulle nuove revisioni ASI nelle due edizioni, Bladesong, Fey Step e Trance. Sul candidato O sono passati 22 casi, compreso il blocco temporaneo delle cure e il confine del turno differente fra le due edizioni. Sul candidato W, 43 scenari di lancio con PostgreSQL includono le dieci famiglie pilota, le eccezioni ai materiali e il lancio da una disciplina acquisita. Le quattro verifiche separate di equivalenza confrontano le due edizioni attraverso le revisioni dei pack. Il rapporto dettagliato rimane nel workspace privato.

## Interfacce

Sul Lenovo TB-8505F fisico in landscape a 1280 × 800, con Chrome 156, il controllo di lancio è rimasto raggiungibile anche dopo l’apertura della tastiera virtuale. L’interazione ha verificato consultazione, attestazione e annullamento senza spesa. Sul telefono emulato il riepilogo e la conferma restano visibili mentre scorrono le opzioni. Le verifiche alle dimensioni iPad usano viewport emulati.

Un browser già collegato come secondo Dungeon Master ha ricevuto il frame WebSocket 114,2 ms dopo la conferma del lancio e mostrato il relativo avviso a 236,9 ms. È un singolo campione locale. Dal pannello Combat il tiro di una creatura è rimasto disponibile dopo un ricaricamento. Un fallimento ha lasciato entrambi gli effetti attivi, mentre il successo nella finestra successiva ha rimosso soltanto Paralizzato.

La dashboard privata apre direttamente tre fotografie offline. Sulla medesima fotografia W, quattro aperture per versione in Chromium a 1440 × 900 hanno confrontato l’interfaccia prima e dopo la correzione della navigazione. La mediana di apertura è passata da 513,25 a 482,40 ms, quella della prima ricerca da 363,70 a 370,80 ms (debounce incluso) e quella del confronto da 117,25 a 118,80 ms. L’HTML aggiornato misura 31.770.423 byte e la memoria JavaScript dopo garbage collection resta circa 63,53 MB. La tabella mostra al massimo 50 righe per pagina. Il browser ha mantenuto filtri, posizione e focus nel ritorno dal dettaglio. [Metriche, navigazione e matrice di conservazione](../../rules-coverage.md)

## Tempi delle transizioni

Stesso test su due checkout separati, due giri di riscaldamento e 50 campioni per operazione. La misura include il router Axum nello stesso processo e PostgreSQL locale. I tempi sono espressi in millisecondi.

| Operazione | Mediana v0.5.9 | Mediana candidato c82ab9d | p95 v0.5.9 | p95 candidato |
| --- | ---: | ---: | ---: | ---: |
| Cambio turno | 12,84 | 11,65 | 19,78 | 16,50 |
| Danno semplice | 10,68 | 9,79 | 16,01 | 16,24 |
| Lettura dei PF | 8,04 | 8,35 | 14,36 | 12,12 |
| Coda RTDungeon vuota | 2,54 | 1,78 | 7,13 | 6,70 |

In un’esecuzione isolata, su 30 interventi fisici, la proposta di reazione ha richiesto una mediana di 14,11 ms e un p95 di 24,98 ms. La risposta con aggiornamento dei PF e creazione del tiro di concentrazione ha richiesto rispettivamente 18,01 e 31,59 ms. La risoluzione del tiro con cessazione della concentrazione ha richiesto 12,20 e 18,79 ms. [Scenari di concentrazione](../../../crates/server/tests/game_hp/concentration.rs) · [Scenari di reazione](../../../crates/server/tests/game_hp/reaction.rs)


Due esecuzioni alternate sul candidato con le opportunità a fine turno e il blocco delle cure hanno dato i seguenti intervalli di p95. Cambio turno 21,88–23,17 ms, danno semplice 15,86–15,91 ms, lettura della coda vuota 9,16–10,47 ms, offerta di reazione 24,95–30,21 ms e risposta con PF e tiro salvezza 35,31–40,03 ms. Nella stessa sessione il candidato precedente aveva registrato 18,15–21,84 ms per il cambio turno e 7,74–7,96 ms per la coda vuota.

Con un lock completo di 14 archivi privati (candidato W), i percorsi HTTP hanno usato schede costruite con fonti, oggetti e riserve differenti. I risultati seguenti comprendono trasporto locale, autorizzazioni e lettura o scrittura PostgreSQL. Il campione combina più casi di lancio, tra cui uno di nono livello.

| Percorso | Richieste | Mediana | p95 |
| --- | ---: | ---: | ---: |
| Modalità disponibili | 79 | 368 ms | 687 ms |
| Anteprima | 53 | 387 ms | 642 ms |
| Salvataggio intenzione | 41 | 358 ms | 555 ms |
| Conferma con aggiornamento dei saldi | 39 | 493 ms | 729 ms |
| Ripetizione della conferma | 39 | 26 ms | 143 ms |

In un collaudo di interfaccia su Chromium, l’apertura di Magia ha richiesto 270,9 ms e quella del dettaglio 68,6 ms. La conferma ha richiesto 236,6 ms e la comunicazione del risultato fisico 123,2 ms. Sono singole misure da interfaccia renderizzata.

## Fotografia intermedia del corpus

Nel candidato W sono state riesaminate 2.217 delle 17.661 voci. Altre 93 hanno una revisione da rivalutare e 15.351 attendono il primo riesame. Il tracker comprende 11.501 obblighi, di cui 11.500 applicabili. Sei obblighi hanno raggiunto L4 con evidenza per le revisioni interessate. Il denominatore meccanico globale è ancora indeterminato. Tutte le 51 righe storiche hanno una decisione motivata, con 41 raccordi parziali e 10 esclusioni dal perimetro del raccordo. [Aggregato del candidato W](../../../contracts/rules/coverage-v0510.aggregate.json)
