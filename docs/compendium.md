# Compendium, Rules Engine e Character Builder

Documento di progettazione del catalogo, delle regole e dei percorsi di creazione del personaggio. Le decisioni di prodotto e le ipotesi tecniche sono raccolte nelle sezioni pertinenti.

## Richieste di Nico e decisioni correnti

- Dare priorità al database delle informazioni di D&D. Organizzare il catalogo a partire dai manuali, così che aggiungere libri come Xanathar o Tasha estenda classi, sottoclassi, razze, sottorazze, incantesimi e altri contenuti. Le pagine della piattaforma sono moduli sviluppabili separatamente.
- La campagna usa le regole 2024 (5.5e). Con il PHB 2024 attivo, il PHB 2014 è escluso per intero dalle fonti della campagna, anche se entrambi sono installati nell’istanza. La scelta vale a livello di libro, anche per le opzioni esclusive del PHB 2014. I supplementi disponibili solo per la 5e che il gruppo usa restano utilizzabili direttamente.
- Consentire al giocatore di costruire la scheda quando entra in campagna. Il Character Builder deve essere interattivo, con il creatore di schede di AideDD come riferimento funzionale. Dalla scheda si devono poter aprire le descrizioni di incantesimi, talenti, privilegi di classe e tratti.
- Il Dungeon Master mantiene l'autorità sulle regole e decide, campo per campo, cosa il giocatore può modificare. Per esempio, un giocatore può scartare o trasferire ciò che possiede secondo i permessi, mentre il Dungeon Master può assegnare oggetti e monete. La rivelazione selettiva del nome del personaggio a singoli personaggi è prevista da subito.
- Il **repository pubblico del sistema** contiene il codice della piattaforma, i contratti e le fixture sintetiche per i test pubblici. Il **repository dei manuali** è un repository Git privato e locale, senza remote. La build pubblica è autonoma. L’installazione di gioco riceve i contenuti privati durante l’importazione.

## Contratti tra catalogo, motore e scheda

Grimoria usa un Compendium installabile e versionato e un Rules Engine distinto. Il Content Schema v1 è il contratto condiviso da pacchetti, importatori, backend ed editor.

| Componente | Responsabilità |
| --- | --- |
| Compendium | Identità e revisioni dei contenuti, fonti, relazioni, traduzioni, metadati delle regole, definizioni dichiarative delle scelte e disponibilità in campagna. |
| Rules Engine | Valuta prerequisiti e scelte dei livelli, applica concessioni e calcola punteggi, PF, CA, velocità e risorse dalle definizioni installate. Ogni contributo meccanico conserva la propria origine. |
| Character | Builder, scheda e inventario. Tiene riferimenti statici alle versioni del catalogo, stato dinamico come PF, monete, slot consumati e oggetti posseduti, e valori calcolati come CA, velocità effettiva e bonus. |
| Platform Core | Campagne, autorizzazioni e rivelazioni per destinatario. Il server valida le operazioni, determina i dati visibili e applica i controlli d'integrità. |

Un **Feature Module** implementa pagine e comportamenti. Un **Content Pack** aggiunge dati dichiarativi installabili. Una meccanica nuova può richiedere un handler nel Rules Engine se va automatizzata. I pacchetti di dati non eseguono codice arbitrario. Il crate `grimoria-compendium` implementa validazione e CLI offline. Server e Studio condividono con il client web lo schema delle categorie. Il Builder usa il modulo di campagna `character-builder`, che dipende da `compendium`. Il server valuta le scelte sui manuali abilitati e visibili al titolare della scheda.

## Entità, fonti e pacchetti

| Concetto | Significato |
| --- | --- |
| Ruleset | Il regolamento della campagna è il 2024. Un contenuto può provenire da un manuale 5e e conserva l’indicazione della propria fonte ed edizione. |
| Sourcebook | Provenienza editoriale, per esempio PHB 2014, PHB 2024, Xanathar o Tasha. Il catalogo può includere anche materiale di terze parti, Unearthed Arcana e homebrew. |
| Content Pack | Unità tecnica di installazione e aggiornamento. Può raccogliere contenuti di uno o più manuali o essere un pacchetto homebrew. |
| Content Entry | Identità stabile di un contenuto. Nome visualizzato, chiave canonica, variante di edizione e revisione del dato richiedono ruoli distinti. |

Il catalogo può conservare identità distinte per le edizioni di un contenuto, per esempio `spell.phb2014.hunters-mark` e `spell.phb2024.hunters-mark`. La risoluzione dell’edizione avviene a livello di manuale. Un’errata riguarda invece la revisione dei dati del pacchetto.

Caso di verifica: installare i due PHB e un supplemento 5e. Attivare il PHB 2024 e il supplemento nella campagna. Il builder offre le opzioni delle due fonti attive e la ricerca di campagna esclude quelle provenienti soltanto dal PHB 2014.

Il formato v1 usa un manifest multifonte e una lista di voci. Ogni fonte dichiara famiglia ed edizione. Il manifest fissa le versioni esatte delle dipendenze. La forma ZIP contiene `manifest.json`, `entries.json` e gli eventuali asset dichiarati con SHA-256. La forma JSON riunisce `manifest` ed `entries` in un solo documento. Identità, revisioni, traduzioni e relazioni sono specificate nel [contratto v1](../contracts/compendium/README.md).

Il modello deve poter estendere le categorie gradualmente. Le categorie proposte comprendono classi e progressioni, sottoclassi, razze/specie e lignaggi, background, talenti, privilegi, tratti, incantesimi e trucchetti, oggetti, armi, armature, scudi e oggetti magici, creature, NPC, condizioni, effetti, tipi di danno, linguaggi, abilità, competenze, azioni, azioni bonus, reazioni, opzioni come invocazioni e stili di combattimento, regole e varianti, tabelle, avventure e lore. L’elenco dei tipi accettati e i campi meccanici di ogni categoria sono definiti nello [schema dei dati](../contracts/compendium/domains/data.schema.json).

## Catalogo in PostgreSQL

Le migrazioni [catalogo](../crates/storage/migrations/0009_compendium.sql), [campagne](../crates/storage/migrations/0010_catalog_campaigns.sql) e [homebrew](../crates/storage/migrations/0011_homebrew.sql) definiscono chiavi e vincoli. Le colonne relazionali rappresentano fonti, release, revisioni, traduzioni, dipendenze e riferimenti. `jsonb` conserva i campi meccanici convalidati per categoria. La transazione di importazione registra anche il fingerprint della revisione e le release esatte a cui puntano le relazioni.

La chiave leggibile di una voce segue `kind.source.slug`. L’identificatore della release e il numero di revisione individuano i dati selezionati da un consumer. Il lock della campagna è esplicito. Le preferenze di lingua appartengono all’account del lettore, così due membri della stessa campagna possono vedere la stessa revisione in lingue diverse.

Un supplemento può aggiungere un incantesimo alla lista di una classe dichiarata in un altro pack. Il validatore controlla il tipo della destinazione e la presenza della release richiesta. La definizione di un incantesimo distingue tempo di lancio, portata, componenti, area con origine e orientamento, durata e condizioni di termine. Il testo localizzato descrive anche gli effetti che il tavolo gestisce manualmente.

Le traduzioni appartengono alla revisione della voce. Il server applica la lingua dell’account e indica quella effettiva nella risposta. In assenza dell’italiano restituisce il testo inglese. La ricerca considera nomi e alias in tutte le lingue permesse, a prescindere da quella scelta per la lettura. Le distanze meccaniche sono espresse in piedi nel formato v1.

Per il lancio sulla mappa, il VTT deve poter ricavare dalla versione dell’incantesimo la forma e le dimensioni dell’area, come posizionarne l’origine e se serve una direzione. La specifica dell’effetto deve indicare se la rappresentazione visiva termina dopo il lancio o persiste sulla mappa. Il flusso di gioco è descritto in [Sessione di gioco](sessione.md#vtt).

## Importatori e provenienza

Il flusso è **fonte → adattatore → formato canonico → validazione → Compendium PostgreSQL**. Per conversione, diagnostica e confronto con l’inventario atteso seguire il [contratto della CLI](../contracts/compendium/import.md). La validazione verifica lo schema, le dipendenze, le relazioni e le versioni. Il backend usa il contenuto installato durante la sessione, senza dipendenze a runtime da API D&D esterne.

- I sorgenti acquisiti per il tavolo e gli adattatori specifici vivono nel repository locale dei manuali. L’inserimento manuale e l’homebrew convergono sul formato canonico. Copertura dei dati e allineamento delle traduzioni italiane si verificano durante la preparazione dei pacchetti.
- I primi pacchetti richiesti coprono Player’s Handbook 2024, Dungeon Master’s Guide, Monster Manual, Xanathar’s Guide to Everything, Tasha’s Cauldron of Everything, Mordenkainen Presents: Monsters of the Multiverse, The Book of Many Things, Eberron: Forge of the Artificer, Fizban’s Treasury of Dragons e Bigby Presents: Glory of the Giants. Il repository pubblico traccia il supporto ai singoli manuali con metadati e criteri di verifica.

## Installazione, versioni e visibilità

1. Da **Manuali** l’Owner seleziona o trascina uno o più file JSON o ZIP. Il server risolve le dipendenze esatte usando le release già installate e gli altri file della selezione, in qualsiasi ordine. Il client mostra i byte caricati e poi l’avanzamento dell’attivazione. Un gruppo valido diventa disponibile nel catalogo dell’istanza in un’unica transazione. Una dipendenza assente, un ciclo o un conflitto identifica il pacchetto da correggere e lascia intatto il catalogo. Reimportare la stessa release immutabile riusa quella installata.
2. Il Dungeon Master sceglie i manuali della campagna. Un lock per campagna fissa il ruleset e la release di ogni pacchetto. I riferimenti delle schede puntano a versioni determinate delle entità.
3. Installare una correzione la rende disponibile. L'aggiornamento della campagna è un'azione esplicita del Dungeon Master, con un diff e un controllo dei personaggi che usano contenuti modificati. Se un aggiornamento modifica o rimuove una voce già usata, il personaggio continua a usare la revisione precedente. Il Dungeon Master può consultare il riepilogo delle schede interessate e scegliere quali aggiornare. L’installazione conserva le release referenziate.

L’**Homebrew Editor** deve coprire tutte le categorie di contenuto del Compendium. Include incantesimi, classi, sottoclassi, specie, armi, condizioni, talenti e regole. Può servire anche a duplicare una definizione come variante di campagna, preservandone la fonte e l'originale. L'obiettivo è permettere al Dungeon Master di comporre anche un intero manuale homebrew come Content Pack direttamente dalla piattaforma. Se il formato dichiarativo copre le meccaniche usate, il pacchetto può essere installato e usato senza modificare o ricompilare l'applicazione. Le visibilità previste sono istanza, singola campagna, accesso riservato al ruolo di Dungeon Master e destinatari autorizzati dopo una rivelazione. Per esempio, un'arma può essere assegnata a un personaggio prima di avere una voce consultabile dagli altri.

Quando il Dungeon Master duplica una voce illustrata, la bozza conserva la provenienza delle immagini e le didascalie tradotte. La pubblicazione verifica la release, la visibilità e la campagna di origine. Per ampliare il pubblico di una variante con immagini riservate, l’autore può rimuoverle singolarmente prima di pubblicare. Una scheda con un riferimento storico continua a caricare le immagini della revisione fissata.

La disponibilità per il Builder dipende dalle impostazioni di campagna e dall'autorizzazione del destinatario. La stessa autorizzazione vale per ricerca, dettagli, riferimenti RTDungeon, creature collegate a token VTT, risposte API, eventi e cache client. Il Platform Core risolve l’identità selettiva. La stessa autorizzazione può coprire classe, specie, background, illustrazione, identità dei PNG e proprietà segrete di oggetti. Una revoca interrompe gli accessi successivi.

### Tabelle con esito da un totale fisico

Il Compendium mostra le intestazioni complete e le note della fonte. Il Dungeon Master può inserire il totale ottenuto al tavolo nelle tabelle con profilo `physicalLookup` v1 e consultare la riga corrispondente nella revisione visualizzata. Se il totale cade in un intervallo privo di esito, la consultazione segnala l’assenza di una riga. Le celle con contenuto riservato seguono la proiezione autorizzata della voce. Il tavolo decide quale colonna, dado o variante usare quando la fonte richiede una scelta. L’esito consultato resta disponibile per l’applicazione delle conseguenze al tavolo.

Nell’editor Homebrew l’opzione **Consulta per totale fisico** abilita i limiti di ogni riga. Lasciare un estremo vuoto per una soglia illimitata da quel lato. Gli estremi dichiarati sono inclusivi salvo selezione di **Escludi il minimo** o **Escludi il massimo**. La validazione rifiuta intervalli vuoti e sovrapposti. Le righe storiche con `roll` restano consultabili nel loro formato. [Fixture di esempio](../contracts/compendium/domains/table.fixture.json) · [Qualifica #471](https://github.com/ImJstNickDev/Grimoria/issues/471)

## Rules Engine e autorità del Dungeon Master

La v0.4 applica le tre modalità alla classe armatura. Il Dungeon Master configura la campagna in **Impostazioni**. In manuale il tavolo inserisce la CA, in assistita il giocatore può accettare il valore suggerito, in automatica il motore applica il calcolo e il Dungeon Master può correggerlo. Un’eccezione a un prerequisito si concede a un talento preciso nella bozza. La motivazione e l’autore restano consultabili. Un’eccezione regolamentare richiede comunque accesso alla voce di catalogo interessata.

Il motore elabora i livelli nell’ordine scelto dal giocatore. Per ogni valore derivato registra i contributi e applica le operazioni dichiarate nel pack. La scheda distingue il massimo calcolato di una risorsa dalla quantità attualmente disponibile. Il runtime di sessione usa quelle fonti per il lancio degli incantesimi, i danni e la durata degli effetti. [Character e runtime delle regole](session-cycle-v05.md#character-e-runtime-delle-regole) · [Durata degli effetti](session-cycle-v05.md#durata-degli-effetti-e-transizioni-di-combattimento)

Le risorse possono avere corrente, massimo, recupero, condizioni d'uso e permessi. Tra gli esempi figurano PF e PF temporanei, spell slot, Pact Magic slot, dadi vita, focus, Wild Shape, Rage e risorse personalizzate. Gli effetti attivi hanno origine, durata, concentrazione, modificatori, condizioni di fine e stacking. Una definizione di oggetto nel catalogo può corrispondere a più istanze di inventario con cariche, condizioni o incantamenti propri.

## Character Builder e Choice Engine

Il giocatore apre **Scheda** nella barra inferiore della campagna per iniziare una bozza guidata o trascrivere il proprio personaggio. Il Dungeon Master accede allo stesso strumento dal workspace **Personaggi**.

- **Creazione guidata.** Il giocatore costruisce il personaggio seguendo le scelte del Compendium. Può anche ricostruire un personaggio già di livello avanzato ripercorrendo le scelte di progressione fino al livello raggiunto.
- **Trascrizione della scheda attuale.** Il giocatore inserisce direttamente il livello raggiunto e ciò che è scritto sulla scheda, compresi PF attuali e massimi, risorse già consumate, monete, oggetti ricevuti e modifiche del Dungeon Master. Può completare la trascrizione anche se non ricorda la sequenza delle scelte ai livelli precedenti.

Entrambi i percorsi attivano immediatamente la stessa scheda giocabile, utilizzabile anche per il successivo avanzamento. Ogni giocatore può avere un solo personaggio attivo per campagna. Se la morte rimane confermata dal Dungeon Master, il personaggio è archiviato e il giocatore può crearne un altro. Caso di verifica: trascrivere un personaggio di livello 7 ferito e in possesso di un oggetto assegnato dal Dungeon Master. All’attivazione mantiene i PF e l’inventario trascritti, senza ricevere una seconda volta l’equipaggiamento iniziale.

Durante la trascrizione il giocatore registra il livello raggiunto, i PF attuali, massimi e temporanei, gli slot incantesimo e Pact Magic, i dadi vita per tipo e le altre risorse con valori attuali e massimi, le monete per denominazione, gli effetti attivi e le correzioni del tavolo. Può lasciare da trascrivere i dadi vita dei quali non conosce il saldo. Il Dungeon Master può registrare esplicitamente le quantità nei controlli di una scheda trascritta già attiva. Il totale dei massimi registrati dei dadi vita non può superare il livello e le risorse personalizzate mantengono i propri nomi e saldi. Può inserire i sei punteggi riportati sulla scheda e indicare specie, background e livelli di classe conosciuti, anche senza ricordarne le scelte precedenti. La scheda conserva le revisioni esatte dei riferimenti scelti nel Compendium.

Se un oggetto già posseduto manca nel Compendium, il giocatore ne registra nome, descrizione e quantità nell’inventario. Dalla scheda attiva il Dungeon Master può salvarne una definizione riservata nella campagna. La release compare tra i pacchetti disponibili e può essere aggiunta alla selezione dei manuali per gli usi successivi. La stessa richiesta restituisce la definizione già pubblicata, mentre l’esemplare posseduto conserva identità, descrizione e quantità.

**Passaggio di livello.** Il Dungeon Master decide quando un personaggio sale di livello. Da quel momento il giocatore può completare nel builder le scelte previste dalla sua progressione. Il tavolo non usa punti esperienza: la scheda e il flusso di avanzamento non richiedono un saldo XP o una soglia da raggiungere.

**Punteggi di caratteristica.** Nella creazione guidata ogni giocatore sceglie il metodo per il proprio personaggio. Giocatori della stessa campagna possono scegliere metodi diversi.

| Metodo | Come si ottengono i sei punteggi base |
| --- | --- |
| Point buy | Il giocatore distribuisce fino a 27 punti tra le caratteristiche. Il builder calcola i costi e mostra i punti rimasti. |
| 4d6, scarta il più basso | Per ciascuno dei sei valori il giocatore tira quattro d6 fisici, scarta il dado più basso e somma gli altri tre. Inserisce nel builder i sei totali ottenuti al tavolo. |
| Serie standard | Il giocatore assegna i valori 15, 14, 13, 12, 10 e 8 alle sei caratteristiche, usando ciascun valore una volta. |

La v0.4.0 conserva in bozza specie, background, punteggi e classe presa a ciascun livello. Una modifica a monte rivaluta le scelte dipendenti. Il riepilogo distingue opzioni ancora da scegliere, requisiti e concessioni. I pacchetti possono dichiarare sostituzioni di talenti o incantesimi a specifici livelli. Le regole di multiclasse si applicano quando cambia la classe scelta nella progressione.

### Creazione guidata

Il percorso usa il livello scelto dal giocatore e le revisioni dei manuali attive nella campagna. Si può salvare anche prima di scegliere un nome. Ogni cambio a monte rivaluta le dipendenze e segnala le selezioni da rivedere.

Lo stepper indica la tappa attiva, le tappe completate, quelle da rivedere e quelle ancora da raggiungere. I comandi diretti portano alle tappe già raggiunte e applicabili fino alla prima tappa da rivedere. Per proseguire si usano **Avanti** e **Indietro** secondo le verifiche di ogni tappa. Durante il ricalcolo la selezione diretta di tappe successive attende l’esito. Le tappe condizionali entrano nel percorso quando applicabili e scompaiono dal contatore quando cessano di esserlo. Da tastiera i pulsanti si attivano con Invio o Spazio e il focus passa al titolo della tappa. Sugli schermi stretti scorre l’elenco delle tappe. [Design system Arcane Editorial](design-system.md) · [Stepper del Builder](https://github.com/ImJstNickDev/Grimoria/issues/372)

Il salvataggio conserva la tappa attiva e quelle raggiunte insieme alla revisione della bozza. Per una bozza precedente il Builder ricostruisce le tappe raggiunte dal percorso applicabile fino alla tappa salvata o ricavata dalle scelte.

La vista **Character Builder** usa una schermata dedicata alla costruzione. Le card di specie, classe e background raggruppano le voci per manuale. Il PHB attivo apre l’elenco, seguito dagli altri manuali per titolo. Dentro ciascun gruppo le voci seguono l’ordine alfabetico del nome visualizzato. Una card si seleziona dalla sua superficie. Il comando testuale **Dettagli** apre il dialogo della revisione autorizzata anche su touch. L’anteprima su hover o focus lascia passare il puntatore. Alla chiusura del dialogo il focus torna al comando che lo ha aperto.

- **Specie.** Le card illustrano le specie delle fonti abilitate. I ritratti autorizzati restano disponibili per la stessa campagna e revisione del catalogo. I tratti e i benefici si consultano nei dettagli.
- **Lignaggio.** Compare quando la specie selezionata offre una scelta di lignaggio, sottospecie o ascendenza. La conversione omette i segnaposto senza nome privi di meccaniche e conserva le varianti base con benefici o scelte. La scelta resta legata alla specie e alla revisione del manuale. Cambiare specie rivaluta i benefici e il percorso. Le card del lignaggio mostrano il nome della singola opzione quando il titolo del catalogo include il prefisso della specie aggiunto dall’importazione.
- **Livello.** Prima di assegnare la classe, il giocatore sceglie il livello complessivo con uno slider da 1 a 20. Il d20 ruota mostrando in primo piano la faccia scelta. Con movimento ridotto la faccia cambia subito. Durante il trascinamento il valore è un’anteprima. Rilasciare lo slider applica alla bozza il livello finale e rivaluta le assegnazioni di classe.
- **Classe.** Il giocatore sceglie la classe iniziale. Il controllo di multiclasse permette di assegnare classi diverse ai singoli livelli.
- **Sottoclasse.** Compare quando la progressione della classe raggiunge il livello previsto per la scelta. Il dialogo distingue livello del personaggio e livello di classe.
- **Background.** Il giocatore sceglie dalle fonti attive tramite schede testuali. L’anteprima e il dialogo permettono di consultare talenti, competenze, dotazione e scelte associate anche prima di selezionare la card. Le scelte effettive compaiono nelle rispettive tappe. Nelle campagne 2024, per le nuove selezioni il Builder esclude i background legacy privi di aumenti e ancora da aggiornare. Un background 2024 autenticamente privo di aumenti resta selezionabile. Per l’homebrew serve una dichiarazione esplicita del comportamento degli aumenti, compreso il caso in cui non siano previsti. Le scelte storiche conservano la revisione e le regole applicate.
- **Punteggi di caratteristica.** Il giocatore assegna i sei punteggi base con uno dei tre metodi descritti sopra. Ogni riga mostra valore base, aumenti applicabili, valore finale e modificatore. Tre stelle ✦ rappresentano i punti d’origine. Ciascuna vale +1 e parte spenta. Toccare un gettone lo assegna alla riga, spostandolo dall’eventuale riga precedente. Un secondo tocco sulla stessa assegnazione lo libera. La riga accetta al massimo due gettoni. Anche un’assegnazione parziale si può salvare e riprendere. L’aumento d’origine 2024 assegna tre punti totali come `+2/+1` o `+1/+1/+1` tra le caratteristiche ammesse dal background, con un massimo di 20 per caratteristica. Il Builder omette il controllo quando il background dichiara che non sono previsti aumenti. Gli aumenti d’origine di specie e lignaggi legacy sono esclusi dal calcolo 2024, mentre gli altri tratti restano applicabili. Le bozze preesistenti conservano la compatibilità 2024 della scelta legacy già salvata. Se la regola di quella scelta consente di ripartire gli aumenti tra tutte e sei le caratteristiche o richiede un talento d’origine, il Builder continua ad applicarla. [Regole ufficiali 2024](https://www.dndbeyond.com/sources/dnd/br-2024/creating-a-character#AdjustAbilityScores)
- **Privilegi di classe.** Il Builder mostra per livello i privilegi automatici e le opzioni che il giocatore può configurare o modificare secondo la progressione. L’intera card di uno stile di combattimento seleziona l’opzione. Il suo comando Dettagli permette di leggerla prima di scegliere. Le correzioni regolamentari seguono i permessi del Dungeon Master.
- **Aumenti di caratteristica di classe.** Le acquisizioni seguono il livello raggiunto nella singola classe. Nei manuali 2024 il giocatore può acquisire il talento ripetibile di aumento oppure un altro talento per cui possiede i prerequisiti. Ogni acquisizione conserva la propria distribuzione. Si può aumentare una caratteristica di 2 oppure due caratteristiche diverse di 1. Il motore controlla il tetto di 20 sui punteggi effettivi al livello dell’acquisizione e scarta interamente una combinazione che lo supera. Le scelte di classe compaiono accanto al livello in **Privilegi di classe** e gli aumenti effettivi concorrono al punteggio finale. Per le progressioni 2014 dichiarate dai pack, il privilegio applica la distribuzione direttamente. Il talento facoltativo previsto dalle regole 2014 resta una decisione al tavolo.
- **Competenze e lingue.** Il giocatore vede concessioni e scelte da completare per origine, tra cui abilità di specie, classe e background, strumenti da background e lingue da specie. Una competenza automatica, per esempio Atletica dal background, non va offerta come nuova competenza ridondante a prescindere dall’ordine delle scelte. Se una modifica a monte introduce la stessa competenza automatica, il Builder indica la selezione da rifare. La competenza effettiva compare una sola volta con la sua provenienza. Abilità, maestrie, strumenti e lingue si scelgono da griglie di card compatte. Anche a quota piena, le alternative idonee delle abilità e delle lingue restano visibili. Deselezionare una card libera un posto nel gruppo. La maestria richiede la competenza corrispondente. Una lingua già acquisita o scelta altrove viene esclusa dalle alternative, anche per Esploratore Esperto.
- **Opzioni.** Il Builder mostra le scelte applicabili, tra cui la scelta iniziale fra le quattro stagioni di Fey Step dell’Eladrin, le opzioni del Ranger e la specialità del background quando prevista. Le descrizioni delle opzioni, comprese le stagioni di Fey Step, si aprono in un dialogo. L’anteprima della Weapon Mastery raccoglie i dati dell’arma e l’eventuale immagine autorizzata, con un segnaposto quando manca. Le alternative della dotazione iniziale e le scelte interne ai kit si completano in **Equipaggiamento e acquisti**.
- **Punti ferita.** Una vista compatta mostra il dado vita, il contributo di Costituzione, i valori per livello e i PF massimi. Il primo livello usa il massimo del dado vita. Ai livelli successivi il giocatore può inserire il risultato del dado tirato fisicamente quando previsto o scegliere il valore fisso.
- **Incantesimi e trucchetti.** Il Builder raggruppa le opzioni per grado dell’incantesimo, con i trucchetti al grado 0. I gruppi e le quote di scelta derivano dalle progressioni delle singole classi e dalle concessioni d’origine. Un riepilogo compatto indica quanti slot sono disponibili per cerchia. La Magia del Patto conserva il proprio conteggio e le quote di scelta seguono la rispettiva classe. Il Compendium si apre già filtrato per il gruppo corrente. Toccare il nome apre la descrizione e il pulsante accanto aggiunge la voce. Le classi che preparano dal libro possono scegliere fra gli incantesimi già appresi nel libro. Le classi che preparano dalla propria lista usano la lista autorizzata. Gli incantesimi sempre preparati seguono le regole della fonte. Il Rules Engine verifica quantità, prerequisiti e sostituzioni dichiarate.

Una fonte può dichiarare `spellcasting.knownRepertoire` con le scuole ammesse e il numero di acquisizioni senza vincolo di scuola ai livelli di classe indicati. Entrambe le quote alimentano un unico repertorio della fonte. La sostituzione eredita il vincolo del posto originario, anche dopo più sostituzioni. La lista e la cerchia massima derivano dai riferimenti esatti della fonte e dalla sua progressione di classe. I trucchetti fissi contano nella quota iniziale di trucchetti e vengono concessi direttamente. Le scelte originarie e le sostituzioni restano nella cronologia. Il lancio usa il repertorio effettivo della fonte. Il Cavaliere Mistico e il Mistificatore Arcano 2014 usano questo contratto nelle nuove revisioni del manuale. Le fonti 2024 usano la preparazione e le precedenti revisioni restano consultabili con i riferimenti acquisiti.
- **Equipaggiamento e acquisti.** Qui confluiscono i kit e le monete di classe iniziale e background. Il giocatore sceglie indipendentemente un ramo per ciascuna origine, anche tra le alternative oltre A e B. La dotazione può includere l’oggetto corrispondente a una competenza scelta per la stessa fonte, con il riferimento e la quantità stabiliti dal pack. Il giocatore apre e richiude a piacere i due gruppi dalla rispettiva intestazione. Scegliere una dotazione lascia aperto il gruppo per consultare i componenti. Quando il gruppo è chiuso, il riepilogo identifica la scelta. Il giocatore può tenere la dotazione e spendere le monete rimaste oppure, se previsto, scegliere un ramo di sole monete e acquistare dal catalogo disponibile in campagna. Prezzi e saldi usano denominazioni leggibili. L’importazione JSON e ZIP conserva le cifre decimali di prezzi e cambi. Il server conserva il valore esatto anche per un prezzo unitario frazionario e calcola il costo del lotto acquistabile. Il dettaglio del portamonete mantiene i tagli fisici. Il server verifica prezzi, disponibilità, quantità e saldo. All’attivazione la scheda riceve gli oggetti concessi e acquistati e le monete residue una volta sola. [Regole ufficiali 2024](https://www.dndbeyond.com/sources/dnd/br-2024/creating-a-character#ChooseStartingEquipment)
- **Identità e profilo.** Il giocatore completa l’identità e può aggiungere genere, allineamento, età, altezza, peso, occhi, pelle, capelli, aspetto, storia, tratti della personalità, ideali, legami e difetti. I campi di profilo sono facoltativi e usano tipi e controlli coerenti con i valori inseriti. Il campo **Età** accetta anni interi e mostra solo il valore numerico durante la modifica. Il campo **Backstory** offre un editor Markdown con un’anteprima stabile. Il renderer conserva il testo come contenuto inerte. Per un valore numerico non valido il campo espone l’errore a puntatore, tastiera, touch e lettori di schermo, mantenendo allineata la riga. Il server applica i permessi della scheda e dei singoli contenuti anche all’anteprima.

**Torna ai personaggi** apre un dialogo quando ci sono modifiche locali o una nuova bozza provvisoria, anche vuota. Il giocatore può salvare e uscire, scartare oppure annullare. Una bozza già salvata e senza modifiche torna direttamente all’elenco. La chiusura o ricarica del browser usa l’avviso nativo quando applicabile. Su una bozza preesistente, lo scarto riguarda le sole modifiche in memoria e preserva eventuali revisioni salvate in parallelo. Su una nuova bozza aperta in questa visita e mai salvata esplicitamente, lo scarto rimuove anche la bozza provvisoria da Personaggi se tale revisione è ancora quella della visita. La freccia Indietro interna continua a navigare fra le tappe.

La creazione guidata segue le regole 2024 e usa le release attive nel Compendium di campagna. Il Dungeon Master può attivare il PHB 2024 insieme ai supplementi 5e adottati dal gruppo. Con il PHB 2024 attivo, il PHB 2014 resta escluso dalla selezione di campagna. Se il Dungeon Master deve ancora attivare i manuali, il Builder attende una fonte di campagna per proporne le opzioni.

L’aggiornamento dei manuali è facoltativo. Per adottare una release più recente, l’Owner la controlla e la installa da **Manuali**. Il Dungeon Master la seleziona dal **Compendium** della campagna. Le schede continuano a usare le revisioni fissate e possono essere migrate singolarmente dopo aver confrontato le modifiche. [Istruzioni di aggiornamento](deploy.md#aggiornare-alla-v043)

Il pacchetto può rappresentare una scelta di due competenze nel campo `choices`. Le tre abilità di questo esempio sono voci dello stesso catalogo. Il campo facoltativo `step` assegna la scelta a una tappa quando i benefici da soli non ne identificano la collocazione. Le release già installate continuano a usare i tipi delle voci e dei benefici dichiarati.

Per un gruppo di rami della dotazione iniziale, `equipment: true` identifica la scelta. Nella v0.4.2 il Builder mostra il gruppo e le sue scelte interne nella tappa Equipaggiamento. Ogni ramo usa `grants` per indicare oggetti e monete con la relativa `quantity` e può usare `choices` per componenti da scegliere. Il Builder risolve i dettagli dei rami sulle revisioni autorizzate per il personaggio.

Un gruppo di allocazione può dichiarare `abilityIncreaseCap` per limitare il valore raggiunto dai propri aumenti additivi positivi. Il limite vale per i singoli punteggi interessati e usa il punteggio già maturato. Un gruppo con una sola selezione mantiene disponibili le alternative compatibili con la sostituzione di quella selezione. Nell’avanzamento da una trascrizione, si parte dai valori registrati sulla scheda e si applicano gli aumenti del nuovo livello.

Se la fonte collega il set da gioco alla competenza, il beneficio `gamingSet` indica in `fromChoice` l’identificativo locale della scelta di competenza, la quantità e le coppie `entry` e `proficiency` autorizzabili. Gli oggetti concreti usano `equipment` con categoria `gaming-set`. Il motore consegna l’oggetto solo quando si applica il beneficio e la scelta della stessa fonte conferisce la competenza corrispondente. Una fonte che lascia libero il set può dichiarare una scelta di equipaggiamento con ID `gaming-set` e concessioni di oggetti. Se manca un referente accessibile, il Builder mostra una nota che consente di concordare il set con Il Dungeon Master.


```json
{
  "id": "competenze",
  "step": "proficiencies",
  "min": 2,
  "max": 2,
  "options": [
    { "id": "orientamento", "grants": [{ "kind": "proficiency", "entry": { "target": "skill.esempio.orientamento" } }] },
    { "id": "osservazione", "grants": [{ "kind": "proficiency", "entry": { "target": "skill.esempio.osservazione" } }] },
    { "id": "equilibrio", "grants": [{ "kind": "proficiency", "entry": { "target": "skill.esempio.equilibrio" } }] }
  ]
}
```

## Verifica delle modifiche

Per la v0.4.2 si verificano anche le scelte dichiarate nei pacchetti, comprese le stagioni e le opzioni di classe, e si misurano caricamento, cambio tappa e risposta alle interazioni su tablet. Il [piano del Builder](piano-builder-v0.4.2.md) raccoglie i casi e le prove.

- Il [motore di costruzione](../crates/compendium/src/builder/mod.rs) accetta input e catalogo già filtrato per il personaggio. L’API [Builder](../crates/server/src/platform/builder/mod.rs) controlla permessi, revisione della bozza o scheda e disponibilità del modulo.
- Quando si porta nel Builder un personaggio attivo della v0.3, la scheda si collega alla stessa identità. Inviti, rivelazioni e riferimenti alla campagna continuano a usare l’identificatore originale.
- L’aggiornamento dei manuali avviene in due passaggi. Il Dungeon Master cambia prima la selezione di campagna, poi apre una scheda interessata, confronta le revisioni e conferma quali riferimenti migrare. Una voce ritirata resta consultabile sulla revisione fissata. Se la scheda o la selezione cambiano dopo l’anteprima, serve un nuovo confronto.
- Il [collaudo pubblico](../tests/builder/README.md) usa pacchetti sintetici, PostgreSQL, il server e il client di produzione. Le prove con i manuali del tavolo e le rispettive sorgenti appartengono al repository locale dei manuali.

## Definizioni operative e censimento

Il formato dei pack supporta definizioni versionate per l’attivazione volontaria, i contributi degli effetti e l’equipaggiamento. Il censimento usa il digest dello ZIP e l’identità della voce per collegare revisioni, obblighi e prove. I due manuali aggiunti al perimetro del tavolo sono *Van Richten’s Guide to Ravenloft* e *Ravenloft: The Horrors Within*. La dashboard privata registra la disponibilità e lo stato di revisione di ciascuna fonte. [Tag](semantic-tags.md) · [Regole](declarative-rules-engine.md) · [Copertura](rules-coverage.md)

## Pack e compatibilità di Magia e condizioni

Le nuove proprietà delle voci sono opzionali e versionate. La fonte acquisita stabilisce quali modalità sono utilizzabili. Gli archivi precedenti rimangono importabili. Per adottare una nuova definizione occorrono la release e le dipendenze fissate, il lock della campagna e, per un riferimento già acquisito, la migrazione della scheda. L’Owner può provare un nuovo focus e il relativo incantesimo con il pack sintetico Glasswork. [Pack](../contracts/rules/fixtures/glasswork.json) · [Adattatori dichiarativi](declarative-rules-engine.md#adattatori-della-magia)

Nelle tabelle con `physicalLookup`, una riga può dichiarare `houseRuleBounds` per un intervallo concordato dal tavolo. L’intervallo deve essere disgiunto da ogni intervallo stampato o aggiunto. I totali aggiunti mostrano «Regola del tavolo» nel risultato. Le celle della fonte e le revisioni precedenti conservano la loro identità.
