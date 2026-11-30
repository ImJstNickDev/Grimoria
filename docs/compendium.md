# Compendium, Rules Engine e Character Builder

Documento di progettazione del catalogo, delle regole e dei percorsi di creazione del personaggio. Le decisioni di prodotto e le ipotesi tecniche sono raccolte nelle sezioni pertinenti.

## Richieste di Nico e decisioni correnti

- Dare priorità al database delle informazioni di D&D. Organizzare il catalogo a partire dai manuali, così che aggiungere libri come Xanathar o Tasha estenda classi, sottoclassi, razze, sottorazze, incantesimi e altri contenuti. Le pagine della piattaforma sono moduli sviluppabili separatamente.
- La campagna usa le regole 2024 (5.5e). Con il PHB 2024 attivo, il PHB 2014 è escluso per intero dalle fonti della campagna, anche se entrambi sono installati nell’istanza. La scelta vale a livello di libro, anche per le opzioni esclusive del PHB 2014. I supplementi disponibili solo per la 5e che il gruppo usa restano utilizzabili direttamente.
- Consentire al giocatore di costruire la scheda quando entra in campagna. Il Character Builder deve essere interattivo, con il creatore di schede di AideDD come riferimento funzionale. Dalla scheda si devono poter aprire le descrizioni di incantesimi, talenti, privilegi di classe e tratti.
- Il DM mantiene l'autorità sulle regole e decide, campo per campo, cosa il giocatore può modificare. Per esempio, un giocatore può scartare o trasferire ciò che possiede secondo i permessi, mentre il DM può assegnare oggetti e monete. La rivelazione selettiva del nome del personaggio a singoli personaggi è prevista da subito.
- Il **repository pubblico del sistema** contiene il codice della piattaforma, i contratti e le fixture sintetiche per i test pubblici. La build deve essere indipendente dalla disponibilità della repo dei manuali. Il **repository privato dei manuali** è un repository Git locale separato. Un remote è facoltativo. I contenuti privati si forniscono in fase di importazione e restano fuori dai test pubblici.

## Contratti tra catalogo, motore e scheda

L’architettura proposta usa un Compendium installabile e versionato e un Rules Engine distinto. Il Content Schema v1 è il futuro contratto condiviso da pacchetti, importatori, backend e moduli.

| Componente | Responsabilità proposta |
| --- | --- |
| Compendium | Identità e revisioni dei contenuti, fonti, relazioni, traduzioni, metadati delle regole, definizioni dichiarative delle scelte e disponibilità in campagna. |
| Rules Engine | Interpreta dati strutturati e valuta le regole applicabili. Esempi: calcolo di slot, PF e CA, verifica di prerequisiti, resistenze e scadenza degli effetti. Il Choice Engine interpreta le definizioni delle scelte. |
| Character | Builder, scheda e inventario. Tiene riferimenti statici alle versioni del catalogo, stato dinamico come PF, monete, slot consumati e oggetti posseduti, e valori calcolati come CA, velocità effettiva e bonus. |
| Platform Core | Campagne, autorizzazioni e rivelazioni per destinatario. Il server valida le operazioni, determina i dati visibili e applica i controlli d'integrità. |

Un **Feature Module** implementa pagine e comportamenti. Un **Content Pack** aggiunge dati dichiarativi installabili. Una meccanica nuova può richiedere un handler nel Rules Engine se va automatizzata. I pacchetti di dati non eseguono codice arbitrario. La struttura proposta colloca `compendium` e `rules-engine` in crate distinti e propone `packages/content-schema` per il contratto condiviso. La collocazione effettiva è da decidere. Nella proposta di DM Studio ibrido, Compendium, Homebrew e Builder sono disponibili sia sul web sia nel client desktop.

## Entità, fonti e pacchetti

| Concetto | Significato proposto |
| --- | --- |
| Ruleset | Il regolamento della campagna è il 2024. Un contenuto può provenire da un manuale 5e e conserva l’indicazione della propria fonte ed edizione. |
| Sourcebook | Provenienza editoriale, per esempio PHB 2014, PHB 2024, Xanathar o Tasha. Il catalogo può includere anche materiale di terze parti, Unearthed Arcana e homebrew. |
| Content Pack | Unità tecnica di installazione e aggiornamento. Può raccogliere contenuti di uno o più manuali o essere un pacchetto homebrew. |
| Content Entry | Identità stabile di un contenuto. Nome visualizzato, chiave canonica, variante di edizione e revisione del dato richiedono ruoli distinti. |

Il catalogo può conservare identità distinte per le edizioni di un contenuto, per esempio `spell.phb2014.hunters-mark` e `spell.phb2024.hunters-mark`. La risoluzione dell’edizione avviene a livello di manuale. Un’errata riguarda invece la revisione dei dati del pacchetto.

Caso di verifica: installare i due PHB e un supplemento 5e. Attivare il PHB 2024 e il supplemento nella campagna. Il builder offre le opzioni delle due fonti attive e la ricerca di campagna esclude quelle provenienti soltanto dal PHB 2014.

Il formato proposto è **JSON con JSON Schema**. L'esempio di `manifest.json` contiene `id`, `name`, `version`, `schemaVersion`, `ruleset`, `publisher`, `source`, `type`, `languages`, `dependencies` e `content`. Alcuni valori di esempio sono `official.phb-2024`, `1.0.0`, `1`, `dnd.2024`, `PHB2024` e `official`. I pacchetti contengono solo le directory pertinenti, con possibili `translations/en-US`, `translations/it-IT` e `assets`. Il contratto dovrà decidere come dichiarare più fonti.

Il modello deve poter estendere le categorie gradualmente. Le categorie proposte comprendono classi e progressioni, sottoclassi, razze/specie e lignaggi, background, talenti, privilegi, tratti, incantesimi e trucchetti, oggetti, armi, armature, scudi e oggetti magici, creature, NPC, condizioni, effetti, tipi di danno, linguaggi, abilità, competenze, azioni, azioni bonus, reazioni, opzioni come invocazioni e stili di combattimento, regole e varianti, tabelle, avventure e lore. Il primo insieme da implementare resta da definire con un caso completo di creazione personaggio.

## Modello PostgreSQL proposto

La proposta usa PostgreSQL e SQLx, con struttura relazionale per identità, vincoli e collegamenti e JSONB validato per i campi specifici di categoria. Ogni categoria ha tipi Rust e uno schema proprio. La possibilità di indicizzare campi JSONB e nomi o descrizioni è una motivazione per la scelta di PostgreSQL. Il DDL, le chiavi e gli indici sono ancora da definire.

| Tabella concettuale | Dati o ruolo |
| --- | --- |
| `content_packs` | `id`, `name`, `type` e identità del pacchetto. |
| `pack_releases` | `id`, `pack_id`, `version` e release immutabile. |
| `content_entries` | `id`, `type`, `canonical_key` e identità stabile dell'entità. |
| `content_entry_versions` | `id`, `entry_id`, `pack_release_id`, `ruleset` e `data` JSONB. |
| `content_relations` | Collegamenti tipizzati fra contenuti. Per esempio, appartenenza a una lista di classe, fonte, tipo di danno o revisione da un'altra edizione. |
| `content_translations` | Nomi e descrizioni localizzati, con il collegamento esatto alla revisione da specificare. |

Una relazione esplicita permette a un pacchetto di aggiungere un incantesimo alla lista di una classe dichiarata in un altro pacchetto. Lo schema per gli incantesimi propone campi per livello, scuola, tempo di lancio, portata, componenti, durata, concentrazione, rituale, danno e tiro salvezza. Restano da rappresentare l'area, le condizioni, le eccezioni, l'esito di un tiro salvezza riuscito, lo scaling e il testo localizzato. I dati dell'esempio servono a discutere la forma del contratto. I test pubblici usano entità sintetiche.

Il modello di traduzione proposto ha una sola identità per entità e meccaniche condivise, nomi e descrizioni localizzati e ricerca anche per nome inglese dall'interfaccia italiana. Due giocatori della stessa campagna possono consultare la scheda e i contenuti in lingue diverse, per esempio italiano e inglese, usando gli stessi riferimenti e le stesse revisioni. Le distanze conservano un'unità canonica, per esempio i piedi, con conversione in metri nell'interfaccia secondo le convenzioni di campagna. Quando manca una traduzione italiana, il Compendium mostra il contenuto in inglese con la lingua indicata. La ricerca usa tutti i nomi disponibili, indipendentemente dalla lingua di visualizzazione. La corrispondenza delle traduzioni a specifiche revisioni resta da definire.

Per il lancio sulla mappa, il VTT deve poter ricavare dalla versione dell’incantesimo la forma e le dimensioni dell’area, come posizionarne l’origine e se serve una direzione. La specifica dell’effetto deve indicare se la rappresentazione visiva termina dopo il lancio o persiste sulla mappa. Il flusso di gioco è descritto in [Sessione di gioco](sessione.md#vtt).

## Importatori e provenienza

Il flusso proposto è **fonte → adattatore → formato canonico → validazione → Compendium PostgreSQL**. La validazione verifica lo schema, le dipendenze, le relazioni e le versioni. Il backend usa il contenuto installato durante la sessione, senza dipendenze a runtime da API D&D esterne.

- I sorgenti acquisiti per il tavolo e gli adattatori specifici vivono nel repository locale dei manuali. L’inserimento manuale e l’homebrew convergono sul formato canonico. Copertura dei dati e allineamento delle traduzioni italiane si verificano durante la preparazione dei pacchetti.
- I primi pacchetti richiesti coprono Player’s Handbook 2024, Dungeon Master’s Guide, Monster Manual, Xanathar’s Guide to Everything, Tasha’s Cauldron of Everything, Mordenkainen Presents: Monsters of the Multiverse, The Book of Many Things, Eberron: Forge of the Artificer, Fizban’s Treasury of Dragons e Bigby Presents: Glory of the Giants. Il repository pubblico traccia il supporto ai singoli manuali con metadati e criteri di verifica.

## Installazione, versioni e visibilità

1. L'Owner dell'istanza installa le release in un catalogo condiviso. Ogni release è immutabile.
2. Il DM sceglie i manuali della campagna. Un lock per campagna fissa il ruleset e la release di ogni pacchetto. I riferimenti delle schede puntano a versioni determinate delle entità.
3. Installare una correzione la rende disponibile. L'aggiornamento della campagna è un'azione esplicita del DM, con un diff e un controllo dei personaggi che usano contenuti modificati. Se un aggiornamento modifica o rimuove una voce già usata, il personaggio continua a usare la revisione precedente. Il Dungeon Master può consultare il riepilogo delle schede interessate e scegliere quali aggiornare. L’installazione conserva le release referenziate.

L’**Homebrew Editor** deve coprire tutte le categorie di contenuto del Compendium. Include incantesimi, classi, sottoclassi, specie, armi, condizioni, talenti e regole. Può servire anche a duplicare una definizione come variante di campagna, preservandone la fonte e l'originale. L'obiettivo è permettere al DM di comporre anche un intero manuale homebrew come Content Pack direttamente dalla piattaforma. Se il formato dichiarativo copre le meccaniche usate, il pacchetto può essere installato e usato senza modificare o ricompilare l'applicazione. Le visibilità previste sono istanza, singola campagna, soli DM e destinatari autorizzati dopo una rivelazione. Per esempio, un'arma può essere assegnata a un personaggio prima di avere una voce consultabile dagli altri.

La disponibilità per il Builder dipende dalle impostazioni di campagna e dall'autorizzazione del destinatario. La stessa autorizzazione vale per ricerca, dettagli, riferimenti RTDungeon, creature collegate a token VTT, risposte API, eventi e cache client. Il Platform Core risolve l’identità selettiva. La stessa autorizzazione può coprire classe, specie, background, illustrazione, identità dei PNG e proprietà segrete di oggetti. Una revoca interrompe gli accessi successivi.

## Rules Engine e autorità del DM

La proposta prevede automazioni configurabili per campagna su singole meccaniche. In modalità manuale o descrittiva si consulta la regola e il tavolo la applica. In modalità assistita il motore suggerisce un calcolo. In modalità automatica lo applica e il DM può correggerlo. Un override regolamentare autorizzato può consentire un talento fuori prerequisiti o un incantesimo senza slot. Il server continua a far rispettare permessi, isolamento e integrità. Alla conferma del lancio si consuma lo slot del livello scelto. Il danno degli incantesimi viene comunicato al Dungeon Master, che applica le variazioni di PF. Vedi [Sessione di gioco](sessione.md).

Il contratto deve coprire **Choices, Grants, Prerequisites, Modifiers, Progression e Resources**. Un modificatore dichiarativo può avere `target`, `operation`, `value`, `unit`, `source` e `condition`. Un modificatore che aggiunge piedi a `movement.walk` contribuisce alla velocità insieme al valore base, ai privilegi, all'equipaggiamento, agli effetti e agli override. L'ordine di composizione, lo stacking e le condizioni formano parte del contratto da discutere. Il motore può usare handler tipizzati per meccaniche complesse.

Le risorse possono avere corrente, massimo, recupero, condizioni d'uso e permessi. Tra gli esempi figurano PF e PF temporanei, spell slot, Pact Magic slot, dadi vita, focus, Wild Shape, Rage e risorse personalizzate. Gli effetti attivi hanno origine, durata, concentrazione, modificatori, condizioni di fine e stacking. Una definizione di oggetto nel catalogo può corrispondere a più istanze di inventario con cariche, condizioni o incantamenti propri.

## Character Builder e Choice Engine

Nico richiede entrambi i percorsi per portare un personaggio al tavolo.

- **Creazione guidata.** Il giocatore costruisce il personaggio seguendo le scelte del Compendium. Può anche ricostruire un personaggio già di livello avanzato ripercorrendo le scelte di progressione fino al livello raggiunto.
- **Trascrizione della scheda attuale.** Il giocatore inserisce direttamente il livello raggiunto e ciò che è scritto sulla scheda, compresi PF attuali e massimi, risorse già consumate, monete, oggetti ricevuti e modifiche del DM. Può completare la trascrizione anche se non ricorda la sequenza delle scelte ai livelli precedenti.

Entrambi i percorsi attivano immediatamente la stessa scheda giocabile, utilizzabile anche per il successivo avanzamento. Ogni giocatore può avere un solo personaggio attivo per campagna. Se la morte rimane confermata dal Dungeon Master, il personaggio è archiviato e il giocatore può crearne un altro. Caso di verifica: trascrivere un personaggio di livello 7 ferito e in possesso di un oggetto assegnato dal Dungeon Master. All’attivazione mantiene i PF e l’inventario trascritti, senza ricevere una seconda volta l’equipaggiamento iniziale.

Durante la trascrizione, se un oggetto già posseduto manca nel Compendium, il giocatore può inserirne direttamente nome e descrizione nell’inventario. Se vuole riutilizzarlo, il DM può salvare quella descrizione come definizione del Compendium e usarla per successive assegnazioni. Il salvataggio nel catalogo lascia al personaggio l’esemplare che possiede già.

**Passaggio di livello.** Il DM decide quando un personaggio sale di livello. Da quel momento il giocatore può completare nel builder le scelte previste dalla sua progressione. Il tavolo non usa punti esperienza: la scheda e il flusso di avanzamento non richiedono un saldo XP o una soglia da raggiungere.

**Punteggi di caratteristica.** Nella creazione guidata ogni giocatore sceglie il metodo per il proprio personaggio. Giocatori della stessa campagna possono scegliere metodi diversi.

| Metodo | Come si ottengono i sei punteggi base |
| --- | --- |
| Point buy | Il giocatore distribuisce il budget tra le caratteristiche. Il builder calcola i costi e mostra i punti rimasti. |
| 4d6, scarta il più basso | Per ciascuno dei sei valori il giocatore tira quattro d6 fisici, scarta il dado più basso e somma gli altri tre. Inserisce nel builder i sei totali ottenuti al tavolo. |
| Serie standard | Il giocatore assegna i valori 15, 14, 13, 12, 10 e 8 alle sei caratteristiche, usando ciascun valore una volta. |

Sequenza proposta per la creazione guidata:

1. Il builder acquisisce dalla campagna il regolamento, i manuali e il livello iniziale.
2. Identità e illustrazione, con informazioni pubbliche e segrete.
3. Classe e specie fra i contenuti consentiti.
4. Background, scelta del metodo per i punteggi di caratteristica e competenze.
5. Scelte dinamiche per talenti, tratti, privilegi, sottoclassi e incantesimi.
6. Equipaggiamento iniziale, assegnato nel contesto autorizzato della creazione.
7. Riepilogo, calcoli e incompatibilità.
8. Finalizzazione con attivazione immediata.

Il Compendium fornisce le definizioni delle scelte e il Choice Engine le interpreta. Questo esempio sintetico esprime una scelta di due abilità che conferisce competenze. I nomi dei campi riprendono l'esempio del brainstorming.

```json
{
  "id": "class.example.skill-proficiencies",
  "type": "choice",
  "selection": { "min": 2, "max": 2 },
  "options": {
    "type": "skill",
    "allowed": ["skill.example.orientation", "skill.example.observation", "skill.example.balance"]
  },
  "grants": { "type": "proficiency" }
}
```

Il modello deve esprimere opzioni condizionali, scelte multiple o annidate, prerequisiti, progressione di classe, multiclassing e concessioni di risorse o modificatori. Il flusso proposto è **bozza salvabile → validazione e calcoli → riepilogo → personaggio attivo**. Cambiando classe o un'altra scelta a monte, si rivalutano le dipendenze e si mantengono le scelte ancora ammissibili. Il Builder è riusabile anche per personaggi con contenuti homebrew, level-up, multiclassing, modifiche autorizzate dal DM e sostituzione di talenti o incantesimi quando prevista dalle regole applicate. AideDD è un riferimento per l'interazione. [AideDD Character Creator](https://www.aidedd.org/dnd-creator/en/)

## Questioni per il prossimo approfondimento

| Area | Domanda da risolvere |
| --- | --- |
| Perimetro iniziale | Quale sequenza di livelli, classi, sottoclassi, background, talenti e incantesimi costituisce il primo percorso 2024 da importare, cercare e usare nel Builder? Quale opzione dei supplementi concordati usare per il primo test integrato? |
| Identità e relazioni | Quali chiavi restano stabili fra release, quali dipendono da edizione e fonte e quali relazioni puntano a una revisione esatta? Come si etichettano le ristampe, le errata e gli adattamenti, anche fra pacchetti? |
| Manifest e risoluzione | Come identificare le diverse edizioni dello stesso manuale nel catalogo? Come dichiarare più fonti, lingue e dipendenze fra release e rilevare i cicli tra pacchetti? |
| Importazione | Quali dati, identificatori di fonte e traduzioni abbiamo realmente? Qual è la forma del rapporto di errore? Quali garanzie di atomicità e reimportazione servono per pacchetti con riferimenti mancanti o installazioni interrotte? |
| Aggiornamenti | Come si rivedono le bozze aperte quando cambia il lock? Come si verificano diff, impatto, migrazione volontaria della scheda e ripristino? |
| Progressione e Choices | Come descrivere livelli 1–20, multiclassing, prerequisiti, scelte annidate, invocazioni, talenti e incantesimi concessi da privilegi o sottoclassi? Quale ordine di risoluzione evita cicli e gestisce scelte precedenti invalidate? |
| Grants, Modifiers e Resources | Quali tipi di concessione e operazioni sono necessari subito? Come comporre bonus, eccezioni, recuperi ed effetti, e dove registrare origine e override? |
| Builder | Quando vincolare la bozza a un lock, come rivederla dopo un cambio del catalogo? Quali anomalie sono avvisi superabili dal DM e quali violano autorizzazioni o integrità? |
| Traduzioni e ricerca | Come indicizzare nomi e alias in tutte le lingue disponibili? Come filtrare risultati, suggerimenti, conteggi e riferimenti per campagna e destinatario? |
| Homebrew e test | Quali visibilità e flussi di pubblicazione servono subito? Quali pacchetti sintetici esercitano importazione, versioni, relazioni fra pacchetti, isolamento, override e creazione o level-up senza accedere alla repo privata? |

Nella sequenza di sviluppo proposta, le fondamenta e il Platform Core precedono lo sviluppo del Compendium. Le decisioni sul Content Schema vengono prima della scheda e del Builder. I test d'integrazione proposti coprono importazioni, permessi, isolamento e protezione degli spoiler. Il ripristino dell'istanza deve considerare PostgreSQL, pacchetti installati e asset.
