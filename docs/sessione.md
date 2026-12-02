# Strumenti di sessione

Questo documento raccoglie i requisiti e le ipotesi per ciò che il Dungeon Master prepara e dirige e per ciò che i giocatori vedono o modificano durante una sessione. Aggiornalo direttamente quando Nico e il Dungeon Master chiariscono un flusso. Le sezioni **Richieste di Nico** derivano dagli appunti del gruppo e dalle precisazioni successive. Le sezioni **Proposta da validare** descrivono opzioni emerse nel brainstorming. Gli esempi servono a verificare il comportamento atteso.

Per ruoli, permessi, protocollo realtime e collegamento locale a OBS, vedi [Architettura](architettura.md). Per le definizioni delle regole, i manuali e la creazione guidata delle schede, vedi [Compendium e Character Builder](compendium.md).

## Esperienza durante la sessione

Dalla v0.4.6 la barra orizzontale in basso mostra **Scheda**, **Mappa**, **RTDungeon** e **Live** sul tablet del giocatore. **Scheda** apre la vista dei propri personaggi, dalla quale si accede alla scheda attiva o alle bozze disponibili. Le altre tre destinazioni mostrano **Non disponibile** finché il relativo modulo di gioco non entra in funzione. Il Dungeon Master usa le sezioni in alto per **Sessione**, **Personaggi**, **Partecipanti**, **Allegati** e **Compendium**, secondo la disponibilità dei moduli. [Design system Arcane Editorial](design-system.md) · [Shell v0.4.6](https://github.com/ImJstNickDev/Grimoria/issues/371)

**Richieste di Nico**

- Il Dungeon Master dirige il gioco e conserva l’autorità sulle regole. I giocatori partecipano da tablet e sono previste interazioni realtime in entrambe le direzioni. Il caso principale è il tavolo in presenza, con supporto anche da remoto.
- La v0.5 sviluppa **Scheda** e le comunicazioni narrative in **RTDungeon**. Il Dungeon Master pubblicherà dalla v0.6 immagini, cinematiche e altri media in **Live** per i destinatari autorizzati dal server. **Mappa** mostrerà dalla v0.8 la scena pubblicata sul VTT. Il Dungeon Master controlla la mappa, vede le schede, gestisce RTDungeon e dirige audio e presentazioni. [Navigazione e flussi in partita](https://github.com/ImJstNickDev/Grimoria/issues/276)
- Il Dungeon Master può invitare un Co-DM con cui condividere la gestione della campagna.
- Tutti i dadi si tirano fisicamente. La piattaforma può chiedere e raccogliere i risultati dei tiri.
- Il lavoro di preparazione del Dungeon Master resta in anteprima fino a un esplicito passaggio in diretta, secondo il modello OBS Studio. Le azioni già realtime restano disponibili durante il gioco.

**Proposta da validare**

Il server valida le azioni, conserva lo stato autorevole e distribuisce le informazioni al pubblico autorizzato. Il DM può autorizzare scelte narrative o regolamentari eccezionali, per esempio permettere un incantesimo senza slot o correggere i PF applicati. Queste eccezioni rispettano comunque l'isolamento tra campagne, i permessi e l'integrità dei dati. Per ciascuna automazione si è ipotizzata una modalità manuale, assistita o automatica con correzione del DM.

Usare i servizi condivisi di permessi, sessione, identità, notifiche, asset e audit. Distinguere le azioni durevoli, come danni, trasferimenti e messaggi, dallo stato corrente, come scena attiva, effetti e video. Presenza, puntatori e ping sono possibili eventi effimeri. Dopo una riconnessione, recuperare gli aggiornamenti autorizzati oppure inviare uno snapshot. Un tablet che ha perso una notifica deve poter ritrovare il relativo messaggio.

### Richiesta di iniziativa

Il DM preme «Tirate iniziativa». Ai giocatori arriva una richiesta sul tablet. Ciascuno tira fisicamente il d20 e invia il totale, comprensivo del proprio bonus di iniziativa. Il DM riceve il totale associato al personaggio. Per esempio, con 14 sul dado e bonus +2, il giocatore comunica 16 e il DM vede 16.

Il DM inserisce anche i totali dei nemici. L’elenco del DM ordina automaticamente i partecipanti per iniziativa decrescente. Il Dungeon Master può correggere l’ordine e premere «Turno successivo» per avanzare. Quando tocca a un giocatore, il suo tablet lo avvisa.

Il Dungeon Master decide per ciascun incontro quali nemici hanno un’iniziativa individuale e quali condividono un’iniziativa. Le due modalità possono convivere anche tra creature dello stesso tipo. Per esempio, un capitano goblin occupa una posizione propria e tre sgherri occupano insieme un’altra posizione, con un solo totale per il gruppo. Sulla mappa ciascuno conserva il proprio token e i propri PF.

Per ogni famiglio o altra creatura affidata a un giocatore, il Dungeon Master sceglie tra turno condiviso con il personaggio e iniziativa propria. Nel turno condiviso il giocatore può muovere entrambi i token. Con iniziativa propria, quando tocca alla creatura il giocatore riceve un avviso distinto che la identifica e può muoverne il token. Il controllo resta allo stesso giocatore in entrambi i casi.

Il DM sceglie quali partecipanti, valori e posizioni nell’ordine dei turni mostrare sul tabellone dei giocatori.

| Modalità | Cosa viene pubblicato |
| --- | --- |
| Pubblici dall’inizio | I totali dei partecipanti visibili sono pubblicati dall’inizio del combattimento. |
| Discover | Durante il primo round, quando un nemico agisce per la prima volta, la sua iniziativa e la sua posizione compaiono sul tabellone e restano visibili nei round successivi. Fino a quel turno la sua posizione resta segreta anche se il token è già visibile sulla mappa. |
| Completamente nascosti | Il tabellone pubblico elenca soltanto i personaggi dei giocatori al tavolo, con i loro valori in ordine di iniziativa. Le iniziative dei nemici restano nella vista del DM per tutto il combattimento, anche dopo che hanno agito. Il giocatore riceve comunque l’avviso quando tocca a lui. |

Un gruppo di nemici segue la stessa modalità di visibilità delle iniziative individuali. In Discover si rivela il totale comune al primo turno del gruppo, rispettando la visibilità di ciascuna creatura.

Il server applica la stessa visibilità agli aggiornamenti realtime e al rientro di un tablet. In Discover, chi si ricollega vede le iniziative già scoperte fino a quel turno. Il server ordina le sole righe pubblicabili per quel destinatario: numeri di posizione, spazi vuoti o anteprime del prossimo turno non devono rivelare la collocazione di un nemico nascosto. Per il nome mostrato vale la normale visibilità dell’identità.

### Altri tiri al tavolo

Il Dungeon Master può inviare richieste di prove di abilità o tiri salvezza a uno o più giocatori. Ciascun destinatario tira fisicamente e comunica il totale. I risultati restano riservati al giocatore che li invia e ai Dungeon Master della campagna.

## RTDungeon e rivelazioni

**Richieste di Nico**

- Il DM invia informazioni realtime a uno o più giocatori. I giocatori possono inviare messaggi a una conversazione privata condivisa dai Dungeon Master della campagna. Se ce ne sono due, entrambi ricevono i messaggi e ciascuno risponde con il proprio nome reale. Mostrare una notifica visiva anche mentre il destinatario usa un'altra pagina. Durante un video la notifica visiva può essere accodata.
- Il DM può inviare un codice segreto rivelabile con animazione.
- Il giocatore può scegliere quale identità mostrare agli altri tra nome reale e nome in gioco. La rivelazione selettiva del nome a singoli personaggi è richiesta fin dalla prima versione. Il giocatore può rivelare il nome del proprio personaggio a un altro personaggio o a tutti.

**Proposta da validare**

- I contenuti narrativi possono essere indirizzati a un utente, a un personaggio, a un gruppo o all'intera campagna.
- Si ipotizzano diversi tipi di contenuto, tra cui messaggi, segreti, reveal, codici, immagini, documenti, scelte, richieste con risposta, riferimenti al Compendium e notifiche di servizio. Gli stati `sent`, `delivered`, `read`, `revealed` e `answered` servono solo dove hanno significato. L'animazione di reveal e il permesso di leggere il contenuto richiedono un flusso coerente.
- Nel pannello del mittente, il DM può consultare lo stato per ciascun destinatario e distinguere una richiesta ancora in attesa di risposta da una già completata. I Dungeon Master della campagna condividono la vista delle conversazioni private e delle relative ricevute.
- Distinguere nome account, nome del personaggio, identità pubblica di campagna ed eventuale alias narrativo. Risolvere l'identità sul server per ciascun destinatario e contesto. Per esempio, un personaggio conosce «Dorian Thalanor» e un altro vede «Lo straniero». Una rivelazione via RTDungeon aggiorna anche token, scheda e lista dei giocatori per il pubblico interessato.
- La visibilità vale per risposte API, messaggi realtime, cache e output OBS. Consegnare solo i campi autorizzati. La revoca può interrompere gli accessi futuri. Una persona può ricordare ciò che ha già letto.
- La stessa infrastruttura potrebbe estendersi ad alias distinti, identità false o multiple, illustrazione reale, razza/specie, classe, background, identità di un NPC, proprietà segrete di un oggetto e altri fatti narrativi.

## Character durante il gioco

**Richieste di Nico**

- La scheda mostra illustrazione, nome, classe e sottoclasse, razza e sottorazza, background, talenti, tratti e privilegi, oltre a dati come velocità e dimensione. Il DM può modificare i campi e scegliere, campo per campo, quali modifiche consentire al giocatore.
- I PF si modificano tramite slider e toccando il numero. Il numero apre un dialogo per scegliere quanti PF togliere o aggiungere. Se si tolgono PF, il dialogo chiede il tipo di danno, per esempio perforante, tagliente, necrotico o radioso.
- Gli effetti magici attivi compaiono in un angolo, con Minecraft e Pokémon come riferimenti per la leggibilità.
- La lista degli incantesimi mostra toggle per segnare gli slot usati e rimanenti per livello. Il nome di un incantesimo apre la sua descrizione. Lo stesso accesso diretto vale per talenti, privilegi di classe e tratti di razza.
- L’inventario può contenere oggetti personalizzati inseriti durante la [trascrizione della scheda](compendium.md#character-builder-e-choice-engine). Il DM può salvarne la definizione nel Compendium per assegnare altri esemplari.
- Equipaggiamento, armi e monete cambiano durante il gioco. Un giocatore può scartare ciò che possiede e trasferire monete a un altro. Il DM assegna risorse, oggetti e denaro. Gli accrediti tra giocatori corrispondono a un addebito al mittente.

- La scheda è attiva appena il giocatore conclude la creazione o la trascrizione. Un giocatore ha al massimo un personaggio attivo per campagna. Alla morte definitiva il personaggio viene archiviato. Il giocatore può quindi crearne un altro. Il Dungeon Master può intervenire sulla condizione di morte.
- I permessi iniziali consentono di aggiornare PF attuali e normali consumi della scheda, fra cui slot e risorse, e di spendere o cedere le monete e gli oggetti già posseduti. Il Dungeon Master può modificare i permessi per campo o azione e assegnare monete e oggetti.
- Cedere un oggetto richiede l'accettazione del destinatario. Posare un oggetto lo rende raccoglibile anche senza una mappa, mediante il registro degli oggetti a terra.
- Confermare il lancio consuma lo slot del livello scelto. Per un incantesimo ad area con mappa, vale la conferma del posizionamento. Senza mappa, si conferma dalla scheda. Annullare prima della conferma lascia disponibile lo slot. Il giocatore comunica i danni al Dungeon Master, che applica le variazioni di PF.
- Il Dungeon Master può avviare un riposo breve o lungo per i personaggi interessati, con recupero secondo le regole della scheda.
- Gli effetti a durata in round contano un round a ogni ritorno al turno di chi li ha attivati. L'indicatore cambia colore quando l'effetto sta per scadere e scompare alla scadenza. Se il combattimento termina prima, il tempo residuo passa al conteggio in secondi, usando circa sei secondi per round.

**Proposta da validare**

- Distinguere riferimenti a entità versionate del Compendium, stato modificabile e valori derivati. Classe, incantesimo, talento e descrizione fanno riferimento al Compendium. PF correnti, monete, slot e inventario appartengono allo stato corrente. CA, velocità effettiva e bonus possono essere calcolati dai dati e dagli effetti.
- Tra i dati di scheda da coprire ci sono anche livello, punteggi di caratteristica e modificatori, competenze e tiri salvezza. Gli indicatori degli effetti possono mostrare la durata residua in round o lo stato della concentrazione.
- Modellare risorse con valori correnti e massimi, regole di recupero, condizioni d'uso e permessi. Il modello può coprire PF temporanei, spell slot, Pact Magic, dadi vita, focus, Wild Shape, Rage e risorse personalizzate. Gli effetti possono avere fonte, durata, concentrazione, modificatori, condizioni di scadenza e regole di cumulo. Il tipo di danno può aiutare il Dungeon Master a valutare resistenze, immunità e vulnerabilità.
- Distinguere definizione e istanza di un oggetto. Due esemplari della stessa spada possono avere nomi, cariche, condizioni o incantamenti diversi. Il DM può assegnare un'arma al personaggio e rivelarne alcune proprietà in un secondo momento. L'equipaggiamento iniziale proviene dal flusso autorizzato del Builder. In sessione, i permessi distinguono ottenimento da una fonte esistente, scarto, trasferimento di oggetti e concessione del DM.
- Trasferire monete con un'operazione atomica e idempotente. Se A ha 100 monete e B ne ha 50, un trasferimento riuscito di 25 produce due saldi a 75. Un errore lascia entrambi i saldi di partenza. Doppio tap, disconnessione o richieste concorrenti consentono un solo addebito per comando valido. Il backend verifica permesso, proprietà e disponibilità. Lo storico permette al DM di ricostruire e correggere operazioni.

## VTT

**Richieste di Nico**

- Mappa per i giocatori e controller per il DM. Il riferimento funzionale è MITHOS. [MITHOS: Game Master's TTRPG Toolkit](https://store.steampowered.com/app/3990740/MITHOS_Game_Masters_TTRPG_Toolkit/)
- **Lancio di un incantesimo ad area.** Quando il giocatore attiva l’incantesimo dalla scheda e il DM ha reso disponibile una mappa, si apre quella mappa. Il giocatore posiziona l’origine dell’area e, per un cono, ne sceglie la direzione. Può vedere l’area prima di confermare. Alla conferma parte l’animazione sulla mappa. Per un effetto istantaneo l’animazione termina e scompare; per un effetto persistente la rappresentazione resta visibile finché l’effetto è attivo. Se manca una mappa disponibile, si salta il posizionamento sul VTT. Toccare il nome per leggere la descrizione resta un’azione distinta dal lancio.
- **Movimento dei token.** Al proprio turno il giocatore può muovere il token del suo personaggio. Ha anche il controllo del movimento dei famigli e delle altre creature che gli sono affidate. Il controllo si determina per singolo token. Il giocatore muove la creatura nel turno assegnato dal Dungeon Master. Fuori dal combattimento, se è pubblicata una mappa, può muovere in tempo reale i token che controlla. Il movimento segue la griglia, il percorso più breve valido e la distanza consentita. I muri e gli ostacoli presenti vincolano il percorso. [Richiesta di iniziativa](#richiesta-di-iniziativa)
- **Informazioni sui nemici.** Il Dungeon Master può nascondere singoli campi per creatura. Il nome parte nascosto. Per una creatura visibile, i giocatori possono vedere l’illustrazione e lo stato qualitativo quando pubblicabili. Sotto o al raggiungimento di 2/3 dei PF massimi compare «Ferito». Sotto o al raggiungimento di 1/3 compare «Morente», che ha precedenza su «Ferito». I PF numerici sono riservati al Dungeon Master.
- Mappe, griglia, token, misura, aree degli incantesimi e rivelazione delle zone costituiscono la base. Muri, luce dinamica e linea di vista sono disponibili come funzioni facoltative per scena.

**Proposta da validare**

- Una scena VTT può contenere mappa, griglia, livelli, token, muri, luci, fog of war, regioni, marcatori ed effetti ambientali. Il backend gestisce lo stato e la visibilità. Il client renderizza ciò che è autorizzato a ricevere.
- Un token può rappresentare un personaggio, una creatura del Compendium o un'entità personalizzata dal DM. Leggere i PF dei personaggi da Character. Un aggiornamento della scheda si riflette sulla rappresentazione autorizzata del token.
- Token, regioni, identità e asset nascosti restano sul server fino a quando il pubblico pertinente può vederli. Il DM può predisporre anche trappole nell'editor. Il rendering client riceve una proiezione già filtrata.
- PixiJS è una proposta per il rendering 2D. La scelta dipende dalle capacità richieste e dalle prestazioni sui tablet.

## Director

**Richieste di Nico.** Preparare le scene, vederne l'anteprima e portarle in diretta con una decisione esplicita, lasciando disponibili le azioni realtime. La piattaforma segue le intenzioni del DM.

**Proposta da validare**

| Stato | Ruolo |
| --- | --- |
| Draft | Bozza persistente e modificabile dal DM autorizzato |
| Preview | Revisione selezionata e visibile ai DM autorizzati prima della pubblicazione |
| Program | Revisione pubblicata al pubblico previsto, associata allo stato dinamico della sessione |

- Una revisione Program resta stabile mentre il DM modifica il Draft. La preparazione di mappe, posizioni iniziali, grafo audio, video e reveal passa per anteprima. Cambiare PF, inviare un messaggio, trasferire monete, muovere un token in gioco, cambiare un layer in riproduzione o lanciare un SFX rimane immediato.
- Una **Director Scene** può raggruppare più moduli. Per «Battaglia nella caverna», il Dungeon Master prepara mappa e token del drago, illuminazione, musica al 40%, filmato d'ingresso, reveal della profezia per il pubblico scelto e, se configurata, la scena OBS. Può pubblicare l'insieme o una sola componente.
- Ogni modulo specifica quali proprietà può applicare, conservare o ripristinare quando si pubblica una scena. Cambiare musica e luci sulla mappa corrente deve preservare le posizioni dei token. Riattivare una scena deve conservare, salvo un'azione esplicita, PF, inventario e stato dei nemici. Eventuali ritorni a configurazioni precedenti rispettano lo stesso confine.
- Una **Cue** è un'azione preparata e attivabile al momento opportuno, anche fuori da una sequenza lineare. Per esempio, far ruggire il drago, mostrare un'immagine, rivelare un'identità a un singolo personaggio o avviare insieme filmato e transizione OBS. Una scena può includere cue che il DM attiverà manualmente.
- Il DM può anche improvvisare un intervento, saltare contenuti preparati o interrompere una riproduzione già in corso.
- Per il Co-DM si ipotizzano bozze condivise, anteprime personali e un Program ufficiale per ciascun output. Il Dungeon Master può dirigere la musica mentre il Co-DM prepara la mappa seguente. Entrambi possono mettere in diretta qualsiasi componente. I controlli di revisione segnalano modifiche incompatibili e pubblicazioni in conflitto.

### Output e OBS

Nico vuole integrare OBS. Il brainstorming propone un'associazione facoltativa tra una Director Scene e una scena OBS. Il Director può richiedere Preview, Program o transizione, controllare sorgenti e mixer e ricevere gli aggiornamenti di scena, transizione e registrazione. Un evento manuale da OBS può attivare una scena della piattaforma se il DM lo ha configurato. La conferma di un comando deve essere riconosciuta come tale per evitare cicli.

Un cambio di Program può essere atomico nel database. Il Take pubblica lo stato ai player e il server inoltra al Bridge il comando per OBS. La risposta di OBS aggiorna lo stato di quell'output nel DM Studio. Tablet, audio e OBS hanno esiti autonomi. Il DM deve vedere quali output hanno effettivamente ricevuto o applicato la transizione, inclusi quelli assenti o in errore. Con OBS chiuso o disconnesso, la sessione continua e il DM vede l'errore dell'output. I dettagli del controllo sul PC del Dungeon Master sono in [Architettura](architettura.md).

Le Browser Sources possono mostrare mappa, schede di gruppo o PF visibili, video, audio, iniziativa e overlay. Si ipotizzano client di sola lettura con credenziali dedicate, collegati direttamente al server e autorizzati per il proprio pubblico. La vista di streaming riceve i soli dati destinati a quel pubblico.

## Media e presentazioni

**Richieste di Nico.** In Live arrivano immagini e cinematiche mandate in diretta dal Dungeon Master e sincronizzate in tempo reale. Quando il Dungeon Master pubblica una presentazione, l’app la porta in primo piano per i soli destinatari e impedisce loro di fermarla o cambiare pagina dall’interfaccia.

**Flusso concordato**

- Una presentazione può essere un singolo contenuto oppure una sequenza multimediale. Il controller gestisce priorità e destinatari. Una nuova presentazione sostituisce quella in corso. Alla fine di quella attiva, ogni tablet torna alla pagina precedente alla prima e mostra le eventuali notifiche visive RTDungeon accodate durante il video.
- Consegnare i file via HTTP, con autorizzazione sugli asset, e usare il realtime per i comandi e lo stato. Precaricare gli asset autorizzati, rilevare i client pronti, indicare un istante di inizio basato sull'orologio del server e correggere lo scarto di riproduzione. La partenza non aspetta i tablet lenti o scollegati. Chi entra o si riconnette durante il video si riallinea alla posizione corrente.
- L'autoplay può richiedere un'interazione iniziale utile anche a sbloccare l'audio. Prevedere un tentativo verificabile di attivazione e riportare i problemi al DM. Il vincolo di presentazione riguarda l'interfaccia. I dispositivi mantengono i controlli del sistema operativo e possono chiudere l'app.

## Motore audio del progetto

**Richieste di Nico.** Costruire il motore nel progetto. Il DM crea e nomina un audio per musica, ambiente o SFX, vi aggiunge layer come archi, percussioni e piano, poi decide in diretta quali sentire. Sono richiesti fade tra layer e transizioni tra brani o asset. Pocket Bard è il riferimento per il controllo dinamico tramite slider. MetaSounds di Unreal Engine ispira la composizione di comportamenti più elaborati. L'obiettivo comprende il motore completo e l'editor a nodi. La consegna può essere distribuita su più versioni, prima della prova al tavolo.

**Proposta da validare**

- Distinguere asset originale, layer nominato, definizione riutilizzabile e istanza in riproduzione. Prevedere parametri, preset, bus del mixer, categorie eventualmente personalizzabili e output fisici o virtuali. Gain, mute e solo, loop, fade, offset, effetti e assegnazione ai bus possono essere proprietà dei layer.
- Un controllo come `Intensity` può far crescere il volume di un layer, farne scendere un altro e farne sentire un terzo solo in un intervallo. Altri parametri possono rappresentare tensione, vento, pioggia o distanza. Un **Soundscape** salvabile e associabile a una scena unisce più definizioni, controllabili singolarmente o tramite parametri condivisi. In una foresta durante un temporale, lo slider della tempesta può alzare la pioggia, modificare il vento, aumentare la frequenza dei tuoni e attenuare la musica.
- Gli stem musicali compatibili condividono la timeline. Se le percussioni entrano a metà brano, possono iniziare alla posizione corrispondente. Si possono offrire entrata immediata, alla posizione corrente, al prossimo battito, alla prossima battuta, al prossimo loop, su timeline indipendente o con trigger casuale. Pioggia e tuoni possono avere tempi propri. Tonalità, arrangiamento e struttura degli stem devono essere compatibili alla fonte.
- Un solo motore a grafo può servire due modalità. L'editor semplice genera un grafo da layer, volumi e slider. L'editor avanzato espone nodi con porte tipizzate per segnali audio, parametri e trigger. I nodi possono rappresentare sorgenti, loop, gain, crossfade, filtri, effetti, curve, condizioni logiche, timer, sequenze, selezioni casuali, invii a un bus ed eventi del Director. Il formato del grafo è serializzabile, versionato e validabile, con operazioni dichiarative. I parametri esposti restano regolabili in diretta.
- Esempi per provare il grafo. Uno slider pilota le curve di gain di archi e percussioni, i due segnali passano al mixer e il riverbero precede il bus musica. Un timer scatena un tuono dopo un intervallo casuale, per esempio 20–40 secondi con un dato preset. All'aumentare dell'intensità del temporale il grafo riduce tale intervallo.
- Per il motore si propongono TypeScript e Web Audio API, AudioWorklet per elaborazioni dedicate e Rust/Wasm se servisse DSP più avanzato. Valutare JSON per i grafi, Svelte Flow per l'editor e FFmpeg e FFprobe per preparazione e analisi degli asset. Precaricare gli stem più brevi e valutare lo streaming per file lunghi in modo da contenere la RAM sui tablet. Asset via HTTP e comandi di sincronizzazione sul canale realtime.
- Il Program può andare alla cassa della stanza, il Monitor alle cuffie del DM, il Broadcast a OBS e un sussurro al tablet del destinatario. L'anteprima audio deve arrivare al Monitor senza farsi sentire in sala. In presenza, individuare un output principale per evitare più copie dello stesso mix in riproduzione nella stanza. La prova prioritaria su Windows usa le casse collegate via jack e le cuffie collegate tramite interfaccia USB, riconosciute dal sistema come due interfacce audio distinte. Per l'eventuale accesso nativo, vedi [Architettura](architettura.md).

## Verifiche da tenere a vista

Scenari ricavati dal brainstorming, utili quando si implementano i relativi flussi.

| Scenario | Comportamento atteso |
| --- | --- |
| Reveal di un nome a un personaggio | Il destinatario vede l'identità autorizzata anche sul VTT. Gli altri giocatori e gli output pubblici continuano a ricevere la propria proiezione. |
| Arma assegnata con una proprietà segreta | L'arma compare nell'inventario del personaggio. La proprietà resta riservata fino alla rivelazione al destinatario. |
| Lancio di un cono sulla mappa pubblicata | Cambiare origine o direzione aggiorna l’anteprima. Confermare avvia l’animazione nella posizione e con l’orientamento scelti. Annullare prima della conferma evita di pubblicare l’effetto. |
| Movimento con due famigli sulla mappa | Il giocatore può muovere il proprio personaggio al suo turno e il famiglio affidatogli quando questo può agire. Il server respinge un comando di movimento per il famiglio dell’altro giocatore. |
| Due trasferimenti concorrenti con saldo limitato | Le verifiche di saldo e proprietà reggono la concorrenza. I retry del medesimo comando producono un solo effetto. |
| Preparazione durante il gioco | La mappa pubblicata resta giocabile. La pubblicazione delle sole luci conserva posizioni, inventario, PF e stato dei nemici. |
| Due DM preparano o pubblicano insieme | Le modifiche incompatibili ricevono un conflitto visibile. L'output mostra una revisione Program coerente. |
| Tablet riconnesso durante una presentazione | Il controller riprende la presentazione autorizzata alla posizione corrente. I messaggi durevoli sono recuperabili. |
| OBS disconnesso mentre una scena va in diretta | Gli output interni ricevono Program. Il DM vede l'esito reale di OBS e può proseguire. |
| Layer musicale aggiunto a metà battuta | Il layer rispetta la modalità temporale selezionata. Il Monitor resta isolato dalle casse. |
