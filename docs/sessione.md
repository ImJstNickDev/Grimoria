# Strumenti di sessione

Questo documento raccoglie i requisiti e le ipotesi per ciò che il Dungeon Master prepara e dirige e per ciò che i giocatori vedono o modificano durante una sessione. Aggiornalo direttamente quando Nico e il Dungeon Master chiariscono un flusso. Le sezioni **Richieste di Nico** derivano dagli appunti del gruppo e dalle precisazioni successive. Le sezioni **Proposta da validare** descrivono opzioni emerse nel brainstorming. Gli esempi servono a verificare il comportamento atteso.

Per ruoli, permessi, protocollo realtime e collegamento locale a OBS, vedi [Architettura](architettura.md). Per le definizioni delle regole, i manuali e la creazione guidata delle schede, vedi [Compendium e Character Builder](compendium.md).

## Esperienza durante la sessione

Nella v0.4.6, come riferimento storico, la barra orizzontale in basso mostra **Scheda**, **Mappa**, **RTDungeon** e **Live**. In quella versione **Scheda** apre l’elenco dei propri personaggi e le altre tre destinazioni mostrano **Non disponibile**. Il Dungeon Master usa le sezioni in alto per **Sessione**, **Personaggi**, **Partecipanti**, **Allegati** e **Compendium**, secondo la disponibilità dei moduli. Il tavolo in presenza è il caso principale. Gli stessi percorsi valgono da remoto. La campagna ammette più Dungeon Master tramite gli inviti di campagna. [Design system Arcane Editorial](design-system.md) · [Shell v0.4.6](https://github.com/ImJstNickDev/Grimoria/issues/371)

Nella v0.5.0 **Scheda** apre il personaggio attivo e mantiene accessibili elenco, bozze e Builder. Le altre destinazioni si collegano ai servizi effettivamente disponibili man mano che vengono consegnati. **Mappa** resta della v0.8. [Character First](session-cycle-v05.md#prima-release-v050--character-first) · [Navigazione del giocatore](https://github.com/ImJstNickDev/Grimoria/issues/276)

### Richiesta di iniziativa

Il Dungeon Master richiede l’iniziativa. Con 14 sul d20 fisico e un bonus di +2, il giocatore invia 16 e il Dungeon Master vede 16. Il Dungeon Master inserisce i totali dei nemici e può correggere l’ordine. Un capitano goblin può occupare una posizione propria e tre sgherri condividerne un’altra, conservando ciascuno i propri PF. Quando tocca al giocatore o a un famiglio con turno indipendente, il tablet identifica chi può agire. La v0.8 collega a quei turni i controlli sulla mappa. [Combattimento e visibilità](session-cycle-v05.md#combattimento)

### Altri tiri al tavolo

Il Dungeon Master invia una richiesta di prova o tiro salvezza ai destinatari scelti. Ciascuno tira fisicamente e comunica il totale, visibile al giocatore che l’ha inviato e ai Dungeon Master della campagna. [RTDungeon e Live](session-cycle-v05.md#rtdungeon-e-live-intero-ciclo-v05x)

## RTDungeon e rivelazioni

Diretta, Inventario narrativo e Chat privata condividono il runtime e le proiezioni. La tab **Live** mostra la stessa Diretta. Quando entra Forced Live, la navigazione applica la chiusura condivisa delle superfici transitorie e conserva la destinazione e il punto di ritorno. La v0.5.3 applica questo passaggio al Program pubblicato. [Diretta e inventario narrativo](rtdungeon.md) Quando un giocatore condivide il nome del proprio personaggio con un destinatario, quel destinatario può vedere «Dorian Thalanor» mentre un altro vede l’alias «Lo straniero». Le superfici disponibili riusano la proiezione d’identità. [RTDungeon e Live](session-cycle-v05.md#rtdungeon-e-live-intero-ciclo-v05x) · [Identità e pubblico](architettura.md#identità-pubblico-e-anti-spoiler)

## Character durante il gioco

La v0.5.0 rende consultabile la scheda privata e abilita le azioni sui PF consentite al giocatore e al Dungeon Master. Per la v0.5.1, A10 approvato comprende Generale, Risorse, Magia, Inventario e Profilo. I comandi della release seguono la selezione della milestone. [RPG Companion](game-ui-design.md) · [Character Runtime](session-cycle-v05.md#seconda-release-v051--character-runtime)

Le armi e le maestrie sono consultabili e gli attacchi si risolvono con dadi fisici al tavolo. L’icona degli effetti apre il pannello della scheda e ne distingue i round in combattimento dallo stato «Attivo» fuori combattimento. Il giocatore può registrare la propria disponibilità dalla barra Combat. La chiusura della sessione conserva l’incontro nello storico e sospende le durate ancora attive. [Conduzione e recupero](combat-encounters.md) [Inventario, equipaggiamento ed economia](session-cycle-v05.md#inventario-equipaggiamento-ed-economia) · [Combattimento](session-cycle-v05.md#combattimento) · [Durate e transizioni](session-cycle-v05.md#durata-degli-effetti-e-transizioni-di-combattimento) · [Game Clock](session-cycle-v05.md#game-clock) · [Storico](session-cycle-v05.md#storico-della-campagna)

## VTT

**Richieste di Nico**

- Mappa per i giocatori e controller per il Dungeon Master. Il riferimento funzionale è MITHOS. [MITHOS: Game Master's TTRPG Toolkit](https://store.steampowered.com/app/3990740/MITHOS_Game_Masters_TTRPG_Toolkit/)
- **Lancio di un incantesimo ad area.** Quando il giocatore attiva l’incantesimo dalla scheda e il Dungeon Master ha reso disponibile una mappa, si apre quella mappa. Il giocatore posiziona l’origine dell’area e, per un cono, ne sceglie la direzione. Può vedere l’area prima di confermare. Alla conferma parte l’animazione sulla mappa. Per un effetto istantaneo l’animazione termina e scompare; per un effetto persistente la rappresentazione resta visibile finché l’effetto è attivo. Se manca una mappa disponibile, si salta il posizionamento sul VTT. Toccare il nome per leggere la descrizione resta un’azione distinta dal lancio.
- **Movimento dei token.** Al proprio turno il giocatore può muovere il token del suo personaggio. Ha anche il controllo del movimento dei famigli e delle altre creature che gli sono affidate. Il controllo si determina per singolo token. Il giocatore muove la creatura nel turno assegnato dal Dungeon Master. Fuori dal combattimento, se è pubblicata una mappa, può muovere in tempo reale i token che controlla. Il movimento segue la griglia, il percorso più breve valido e la distanza consentita. I muri e gli ostacoli presenti vincolano il percorso. [Richiesta di iniziativa](#richiesta-di-iniziativa)
- **Informazioni sui nemici.** Il Dungeon Master può nascondere singoli campi per creatura. Il nome parte nascosto. Per una creatura visibile, i giocatori possono vedere l’illustrazione e lo stato qualitativo quando pubblicabili. Sotto o al raggiungimento di 2/3 dei PF massimi compare «Ferito». Sotto o al raggiungimento di 1/3 compare «Morente», che ha precedenza su «Ferito». I PF numerici sono riservati al Dungeon Master.
- Mappe, griglia, token, misura, aree degli incantesimi e rivelazione delle zone costituiscono la base. Muri, luce dinamica e linea di vista sono disponibili come funzioni facoltative per scena.

**Proposta da validare**

- Una scena VTT può contenere mappa, griglia, livelli, token, muri, luci, fog of war, regioni, marcatori ed effetti ambientali. Il backend gestisce lo stato e la visibilità. Il client renderizza ciò che è autorizzato a ricevere.
- Un token può rappresentare un personaggio, una creatura del Compendium o un'entità personalizzata dal Dungeon Master. Leggere i PF dei personaggi da Character. Un aggiornamento della scheda si riflette sulla rappresentazione autorizzata del token.
- Token, regioni, identità e asset nascosti restano sul server fino a quando il pubblico pertinente può vederli. Il Dungeon Master può predisporre anche trappole nell'editor. Il rendering client riceve una proiezione già filtrata.
- PixiJS è una proposta per il rendering 2D. La scelta dipende dalle capacità richieste e dalle prestazioni sui tablet.

## Director

**Richieste di Nico.** Preparare le scene, vederne l'anteprima e portarle in diretta con una decisione esplicita, lasciando disponibili le azioni realtime. La piattaforma segue le intenzioni del Dungeon Master. Nella v0.6 il Director orchestra anche i contenuti Live già sviluppati nel ciclo v0.5.x.

**Proposta da validare**

| Stato | Ruolo |
| --- | --- |
| Draft | Bozza persistente e modificabile dal Dungeon Master autorizzato |
| Preview | Revisione selezionata e visibile ai Dungeon Master autorizzati prima della pubblicazione |
| Program | Revisione pubblicata al pubblico previsto, associata allo stato dinamico della sessione |

- Una revisione Program resta stabile mentre il Dungeon Master modifica il Draft. La preparazione di mappe, posizioni iniziali, grafo audio, video e reveal passa per anteprima. Cambiare PF, inviare un messaggio, trasferire monete, muovere un token in gioco, cambiare un layer in riproduzione o lanciare un SFX rimane immediato.
- Una **Director Scene** può raggruppare più moduli. Per «Battaglia nella caverna», il Dungeon Master prepara mappa e token del drago, illuminazione, musica al 40%, filmato d'ingresso, reveal della profezia per il pubblico scelto e, se configurata, la scena OBS. Può pubblicare l'insieme o una sola componente.
- Ogni modulo specifica quali proprietà può applicare, conservare o ripristinare quando si pubblica una scena. Cambiare musica e luci sulla mappa corrente deve preservare le posizioni dei token. Riattivare una scena deve conservare, salvo un'azione esplicita, PF, inventario e stato dei nemici. Eventuali ritorni a configurazioni precedenti rispettano lo stesso confine.
- Una **Cue** è un'azione preparata e attivabile al momento opportuno, anche fuori da una sequenza lineare. Per esempio, far ruggire il drago, mostrare un'immagine, rivelare l'identità di un PNG a un singolo personaggio o avviare insieme filmato e transizione OBS. Una scena può includere cue che il Dungeon Master attiverà manualmente.
- Il Dungeon Master può anche improvvisare un intervento, saltare contenuti preparati o interrompere una riproduzione già in corso.
- Per la collaborazione tra Dungeon Master si ipotizzano bozze condivise, anteprime personali e un Program ufficiale per ciascun output. Il Dungeon Master può dirigere la musica mentre un altro Dungeon Master prepara la mappa seguente. Entrambi possono mettere in diretta qualsiasi componente. I controlli di revisione segnalano modifiche incompatibili e pubblicazioni in conflitto.

### Output e OBS

Nico vuole integrare OBS. Il brainstorming propone un'associazione facoltativa tra una Director Scene e una scena OBS. Il Director può richiedere Preview, Program o transizione, controllare sorgenti e mixer e ricevere gli aggiornamenti di scena, transizione e registrazione. Un evento manuale da OBS può attivare una scena della piattaforma se il Dungeon Master lo ha configurato. La conferma di un comando deve essere riconosciuta come tale per evitare cicli.

Un cambio di Program può essere atomico nel database. Il Take pubblica lo stato ai player e il server inoltra al Bridge il comando per OBS. La risposta di OBS aggiorna lo stato di quell'output in Grimoria Studio. Tablet, audio e OBS hanno esiti autonomi. Il Dungeon Master deve vedere quali output hanno effettivamente ricevuto o applicato la transizione, inclusi quelli assenti o in errore. Con OBS chiuso o disconnesso, la sessione continua e il Dungeon Master vede l'errore dell'output. I dettagli del controllo sul PC del Dungeon Master sono in [Architettura](architettura.md).

Le Browser Sources possono mostrare mappa, stato autorizzato di gruppo, video, audio, iniziativa e overlay. Si ipotizzano client di sola lettura con credenziali dedicate, collegati direttamente al server e autorizzati per il proprio pubblico. La vista di streaming riceve i soli dati destinati a quel pubblico.

## Media e presentazioni

La v0.5.4 collega la [timeline multimediale](synchronized-live.md) al Program individuale di RTDungeon. Il Director della v0.6 riusa quei servizi per coordinare scene e Cue. [Media e sincronizzazione](session-cycle-v05.md#media-e-sincronizzazione--trasferiti-dalla-v06-al-ciclo-v05x)

## Motore audio del progetto

**Richieste di Nico.** Costruire il motore nel progetto. Il Dungeon Master crea e nomina un audio per musica, ambiente o SFX, vi aggiunge layer come archi, percussioni e piano, poi decide in diretta quali sentire. Sono richiesti fade tra layer e transizioni tra brani o asset. Pocket Bard è il riferimento per il controllo dinamico tramite slider. MetaSounds di Unreal Engine ispira la composizione di comportamenti più elaborati. L'obiettivo comprende il motore completo e l'editor a nodi. La consegna può essere distribuita su più versioni, prima della prova al tavolo.

**Proposta da validare**

- Distinguere asset originale, layer nominato, definizione riutilizzabile e istanza in riproduzione. Prevedere parametri, preset, bus del mixer, categorie eventualmente personalizzabili e output fisici o virtuali. Gain, mute e solo, loop, fade, offset, effetti e assegnazione ai bus possono essere proprietà dei layer.
- Un controllo come `Intensity` può far crescere il volume di un layer, farne scendere un altro e farne sentire un terzo solo in un intervallo. Altri parametri possono rappresentare tensione, vento, pioggia o distanza. Un **Soundscape** salvabile e associabile a una scena unisce più definizioni, controllabili singolarmente o tramite parametri condivisi. In una foresta durante un temporale, lo slider della tempesta può alzare la pioggia, modificare il vento, aumentare la frequenza dei tuoni e attenuare la musica.
- Gli stem musicali compatibili condividono la timeline. Se le percussioni entrano a metà brano, possono iniziare alla posizione corrispondente. Si possono offrire entrata immediata, alla posizione corrente, al prossimo battito, alla prossima battuta, al prossimo loop, su timeline indipendente o con trigger casuale. Pioggia e tuoni possono avere tempi propri. Tonalità, arrangiamento e struttura degli stem devono essere compatibili alla fonte.
- Un solo motore a grafo può servire due modalità. L'editor semplice genera un grafo da layer, volumi e slider. L'editor avanzato espone nodi con porte tipizzate per segnali audio, parametri e trigger. I nodi possono rappresentare sorgenti, loop, gain, crossfade, filtri, effetti, curve, condizioni logiche, timer, sequenze, selezioni casuali, invii a un bus ed eventi del Director. Il formato del grafo è serializzabile, versionato e validabile, con operazioni dichiarative. I parametri esposti restano regolabili in diretta.
- Esempi per provare il grafo. Uno slider pilota le curve di gain di archi e percussioni, i due segnali passano al mixer e il riverbero precede il bus musica. Un timer scatena un tuono dopo un intervallo casuale, per esempio 20–40 secondi con un dato preset. All'aumentare dell'intensità del temporale il grafo riduce tale intervallo.
- Per il motore si propongono TypeScript e Web Audio API, AudioWorklet per elaborazioni dedicate e Rust/Wasm se servisse DSP più avanzato. Valutare JSON per i grafi, Svelte Flow per l'editor e FFmpeg e FFprobe per preparazione e analisi degli asset. Precaricare gli stem più brevi e valutare lo streaming per file lunghi in modo da contenere la RAM sui tablet. Asset via HTTP e comandi di sincronizzazione sul canale realtime.
- Il Program può andare alla cassa della stanza, il Monitor alle cuffie del Dungeon Master, il Broadcast a OBS e un sussurro al tablet del destinatario. L'anteprima audio deve arrivare al Monitor senza farsi sentire in sala. In presenza, individuare un output principale per evitare più copie dello stesso mix in riproduzione nella stanza. La prova prioritaria su Windows usa le casse collegate via jack e le cuffie collegate tramite interfaccia USB, riconosciute dal sistema come due interfacce audio distinte. Per l'eventuale accesso nativo, vedi [Architettura](architettura.md).

## Verifiche da tenere a vista

Scenari ricavati dal brainstorming, utili quando si implementano i relativi flussi.

| Scenario | Comportamento atteso |
| --- | --- |
| Il proprietario rivela il nome del proprio personaggio a un destinatario | Il destinatario vede l'identità autorizzata. Con il futuro VTT vale la stessa proiezione. Gli altri giocatori e gli output pubblici ricevono solo le informazioni autorizzate per loro. |
| Arma assegnata con una proprietà segreta | L'arma compare nell'inventario del personaggio. La proprietà resta riservata fino alla rivelazione al destinatario. |
| Lancio di un cono sulla mappa pubblicata | Cambiare origine o direzione aggiorna l’anteprima. Confermare avvia l’animazione nella posizione e con l’orientamento scelti. Annullare prima della conferma evita di pubblicare l’effetto. |
| Movimento con due famigli sulla mappa | Il giocatore può muovere il proprio personaggio al suo turno e il famiglio affidatogli quando questo può agire. Il server respinge un comando di movimento per il famiglio dell’altro giocatore. |
| Due trasferimenti concorrenti con saldo limitato | Le verifiche di saldo e proprietà reggono la concorrenza. I retry del medesimo comando producono un solo effetto. |
| Preparazione durante il gioco | La mappa pubblicata resta giocabile. La pubblicazione delle sole luci conserva posizioni, inventario, PF e stato dei nemici. |
| Due Dungeon Master preparano o pubblicano insieme | Le modifiche incompatibili ricevono un conflitto visibile. L'output mostra una revisione Program coerente. |
| Tablet riconnesso durante una presentazione | Il controller riprende la presentazione autorizzata alla posizione corrente. I messaggi durevoli sono recuperabili. |
| OBS disconnesso mentre una scena va in diretta | Gli output interni ricevono Program. Il Dungeon Master vede l'esito reale di OBS e può proseguire. |
| Layer musicale aggiunto a metà battuta | Il layer rispetta la modalità temporale selezionata. Il Monitor resta isolato dalle casse. |
