# Grimoria · specifiche e roadmap

Nico (ImJstNickDev) e il Dungeon Master stanno progettando la piattaforma per il loro gruppo. Il caso principale è il tavolo in presenza, con un tablet per giocatore e la postazione di regia del Dungeon Master. Gli stessi client devono permettere anche la partecipazione da remoto al server del gruppo. Questo orienta due scelte pratiche: in sala il mix comune può uscire da una sola cassa e ciascun tablet riceve la vista del proprio personaggio. Codex cura implementazione e flusso di sviluppo. Il sistema viene sviluppato nel repository pubblico Grimoria.

## Dove riprendere

La [v0.1.0](https://github.com/ImJstNickDev/Grimoria/releases/tag/v0.1.0) ha distribuito le fondamenta del server, il client condiviso e Studio con Electron. La [v0.2.0](https://github.com/ImJstNickDev/Grimoria/releases/tag/v0.2.0) ha introdotto il Platform Core con accesso a invito, campagne e ruoli, personaggi con visibilità per pubblico, impostazioni, PWA e funzioni realtime di sessione. La [v0.2.1](https://github.com/ImJstNickDev/Grimoria/releases/tag/v0.2.1) rivede l’interfaccia del client web e della PWA, oltre alla schermata di connessione di Grimoria Studio. Seguire il [deploy](deploy.md) per inizializzare un’istanza, creare il primo Owner e invitare il gruppo. La [pipeline di pubblicazione](pubblicazione.md) distribuisce Studio per Windows e Linux e l’immagine OCI per Linux amd64.

La [v0.3.0](https://github.com/ImJstNickDev/Grimoria/releases/tag/v0.3.0) ha introdotto i Content Pack, le release per campagna e l’editor homebrew. La [qualifica dei manuali](../contracts/compendium/manual-verification.md) riporta i conteggi e le lingue disponibili. La v0.4 collega la scheda alle scelte e alle revisioni del Compendium. I due percorsi di ingresso, l’avanzamento narrativo e gli interventi del Dungeon Master sono descritti in [Compendium e Character Builder](compendium.md). Le prove al tavolo inizieranno quando il gruppo giudicherà il sistema pronto.

La [v0.4.1 pubblicata](https://github.com/ImJstNickDev/Grimoria/releases/tag/v0.4.1) ha introdotto la [creazione guidata](compendium.md#creazione-guidata), dagli elementi di origine al profilo del personaggio. Le istruzioni per aggiornare un’istanza e adottare nuove release dei manuali sono nella [guida al deploy](deploy.md#aggiornare-alla-v041).

La [v0.4.2](https://github.com/ImJstNickDev/Grimoria/releases/tag/v0.4.2) ha ridotto la latenza del Builder e introdotto le card di origine e classe. La v0.4.3 estende le card con anteprime e dialoghi, rifinisce le scelte e il profilo e permette all’Owner di installare un gruppo di manuali. Comportamenti e vincoli sono nel [contratto del Builder e del Compendium](compendium.md).

La v0.4.4 separa la scelta del lignaggio e del livello dalla classe. La sequenza e il comportamento delle tappe condizionali sono descritti nella [creazione guidata](compendium.md#creazione-guidata).

La v0.4.6 applica [Arcane Editorial](design-system.md) al Web, alla PWA e al launcher di Studio. Introduce Shadowfell e Celestia, la navigazione di campagna per ruolo e lo stepper del Character Builder. [Aggiornare alla v0.4.6](deploy.md#aggiornare-alla-v046)

La v0.5.0 **Character First** apre la scheda attiva e introduce permessi di campagna e individuali, divulgazioni volontarie, PF interattivi e storico delle operazioni. Il [registro di copertura](../contracts/rules/README.md) identifica le meccaniche PF qualificate e i casi affidati al tavolo. [Aggiornare alla v0.5.0](deploy.md#aggiornare-alla-v050)

La v0.5.2 **Rest & Recovery** introduce i riposi dichiarati dal Dungeon Master, le scelte persistenti del giocatore e la prima gestione operativa degli effetti. In Profilo si gestiscono il ritratto e il punto focale. La freccia della campagna torna all’elenco dei personaggi dalla scheda. [Ambito e cinque issue](session-cycle-v05.md#terza-release-v052--rest--recovery) · [Aggiornare alla v0.5.2](deploy.md#aggiornare-alla-v052) · [Note di versione](../CHANGELOG.md)

La v0.5.3 **Narrative Foundation** attiva RTDungeon e Live. Il Dungeon Master può preparare una lettera, pubblicarla a destinatari scelti, chiedere un tiro fisico e consultare le risposte. [Guida a RTDungeon](rtdungeon.md) · [Aggiornare alla v0.5.3](deploy.md#aggiornare-alla-v053)

La v0.5.4 **Synchronized Live** aggiunge le sequenze multimediali, la regia per destinatario e la presentazione cinematografica. [Sequenze e timeline](synchronized-live.md) · [Qualifica integrata #428](https://github.com/ImJstNickDev/Grimoria/issues/428)

Con la v0.5.5 **Narrative Engine** si possono comporre esperienze interattive in Libreria, simularle in privato e condurle dalla regia di RTDungeon. Il contratto condiviso di editor, runtime e proiezioni è nella [specifica Narrative Engine](narrative-engine.md). [Milestone e qualifica](https://github.com/ImJstNickDev/Grimoria/milestone/23)

La v0.5.6 **Narrative Studio** completa la composizione in Blocchi e Nodi nella Libreria di RTDungeon. [Guida, modelli e debug](narrative-studio.md) · [Aggiornamento](deploy.md#aggiornare-alla-v056)

La v0.5.7 **Inventory & Economy** introduce beni persistenti, borsa operativa, depositi e ricompense materiali. [Guida a Inventario ed economia](inventory-economy.md) · [Evidenze della qualifica](evidenze/v057/README.md)

La v0.5.8 **Combat & Encounters** collega la Libreria incontri ai turni effettivi, alle disponibilità e alle durate degli effetti. [Guida a Combattimento](combat-encounters.md) · [Qualifica al tavolo](evidenze/v058/README.md) · [Aggiornamento](deploy.md#aggiornare-alla-v058)

La v0.5.9 **Declarative Rules Foundation** introduce capacità componibili, tag dell’equipaggiamento e un tracker degli obblighi per revisione. Il censimento include anche *Ravenloft: The Horrors Within* e *Van Richten’s Guide to Ravenloft*. La parità del ciclo rimane aperta nella #387. [Regole dichiarative](declarative-rules-engine.md) · [Censimento](rules-coverage.md) · [Qualifica e misure](evidenze/v059/README.md) · [Milestone](https://github.com/ImJstNickDev/Grimoria/milestone/27)

La selezione **v0.5.10 Magic & Conditions** riguarda il lancio, la risoluzione al tavolo e la qualifica delle meccaniche abilitate. Le decisioni del tavolo su incantesimi, effetti e oggetti sono registrate per revisione. La #457 conserva la coda del censimento residuo nella Development Pool. [Decisioni del tavolo](magic-conditions.md#decisioni-del-tavolo-per-revisione) · [Censimento #457](https://github.com/ImJstNickDev/Grimoria/issues/457) · [Milestone](https://github.com/ImJstNickDev/Grimoria/milestone/28)


La selezione corrente è **v0.5.11 Rules Parity**. Il contratto di ciclo raccoglie le famiglie selezionate, la fotografia di partenza e i criteri di qualifica. Il lavoro sui pack riparte dalla stampa esatta delle dipendenze operative e dai rami facoltativi scelti al tavolo. [Dipendenze operative](rules-coverage.md#citazioni-esterne-al-lock) · [Talenti alternativi all’ASI di classe 2014](../contracts/compendium/README.md) · [Scatto con più velocità nel 2024](combat-encounters.md) · [Session Cycle](session-cycle-v05.md#selezione-v0511--rules-parity) · [Milestone](https://github.com/ImJstNickDev/Grimoria/milestone/29)

La v0.6 orchestra i moduli con il Director e la Mappa VTT resta prevista per la v0.8.

| Per lavorare su | Leggi | Contratto che attraversa più moduli |
| --- | --- | --- |
| Temi, tipografia, componenti e navigazione per ruolo | [Design system Arcane Editorial](design-system.md) | Web, PWA e launcher usano gli stessi ruoli visivi. |
| Scheda di gioco, testata, statistiche, risorse e accessibilità | [RPG Companion](game-ui-design.md) | La UI usa proiezioni autorizzate e distingue consultazione e comandi. |
| Studio, launcher e pacchetti desktop | [Grimoria Studio](studio.md) | Launcher locale, client web condiviso e separazione delle API native. |
| Account, campagne, realtime e PWA | [Platform Core](platform-core.md) | Il server valida i comandi e costruisce la vista autorizzata per ciascun destinatario. |
| Piattaforme client, integrazione OBS e sviluppi successivi | [Architettura](architettura.md) | Client web, app desktop e runtime locale cooperano attraverso interfacce definite. |
| Manuali, homebrew, regole, scelta e progressione del personaggio | [Compendium e builder](compendium.md) | La scheda deve poter risalire al contenuto e alla versione effettivamente scelti. |
| RTDungeon, scheda in partita, VTT, regia, audio e presentazioni | [Sessione di gioco](sessione.md) | Il Dungeon Master decide cosa entra in diretta, chi lo riceve e cosa può modificare il giocatore. |
| Repository, issue, milestone, PR, pubblicazione e Compose di produzione | [Sviluppo e release](sviluppo-e-release.md) | Il sistema deve poter essere costruito e distribuito pubblicamente tenendo privati i dati dei manuali. |

## Dipendenze per lo sviluppo

L’ordine operativo è tracciato nelle [milestone GitHub](https://github.com/ImJstNickDev/Grimoria/milestones). Ogni issue descrive il motivo, il comportamento da implementare e i criteri di accettazione. Nel ciclo v0.5.x le issue non ancora selezionate restano nella pool non versionata; solo le release concordate ricevono milestone numeriche.

| Versione | Risultato previsto |
| --- | --- |
| [v0.1](https://github.com/ImJstNickDev/Grimoria/milestone/1) | Fondamenta distribuibili, prova del runtime desktop e pipeline di rilascio. |
| [v0.2](https://github.com/ImJstNickDev/Grimoria/milestone/2) | Platform Core, autorizzazioni, PWA e realtime. |
| [v0.2.1](https://github.com/ImJstNickDev/Grimoria/milestone/11) | Revisione visiva di accesso, campagne e launcher di Studio. |
| [v0.3](https://github.com/ImJstNickDev/Grimoria/milestone/3) | Compendium, dieci manuali, traduzioni e homebrew. |
| [v0.4](https://github.com/ImJstNickDev/Grimoria/milestone/4) | Rules Engine, builder, trascrizione e avanzamento. |
| [v0.4.1](https://github.com/ImJstNickDev/Grimoria/milestone/12) | Creazione guidata a tappe, aumenti di caratteristica, selezione degli incantesimi e acquisti iniziali. |
| [v0.4.2](https://github.com/ImJstNickDev/Grimoria/milestone/13) | Revisione del Builder su tablet, correttezza delle scelte e dei dati, ripresa della bozza e prestazioni. [Piano del Builder](piano-builder-v0.4.2.md). |
| [v0.4.3](https://github.com/ImJstNickDev/Grimoria/milestone/14) | Interazioni e regole del Builder, layout adattivo e importazione multipla con dipendenze. |
| [v0.4.4](https://github.com/ImJstNickDev/Grimoria/milestone/15) | Lignaggi, livello, selezioni per manuale e interazioni delle card del Builder. |
| [v0.4.5](https://github.com/ImJstNickDev/Grimoria/milestone/16) | Selettore di livello con d20 animato, alternative di abilità e lingue a quota piena, nomi dei lignaggi, campo Età e tipografia della piattaforma. |
| [v0.4.6](https://github.com/ImJstNickDev/Grimoria/milestone/17) | Arcane Editorial, temi locali, shell per ruolo, stepper del Builder e revisione del launcher Studio. |
| [Ciclo v0.5.x](https://github.com/ImJstNickDev/Grimoria/milestone/5) | Pool non versionata: [contratto e selezione delle release](session-cycle-v05.md). |
| [v0.5.0](https://github.com/ImJstNickDev/Grimoria/milestone/18) | Character First: scheda, privacy, permessi, PF e fondamenta condivise. |
| [v0.5.1](https://github.com/ImJstNickDev/Grimoria/milestone/19) | Character Runtime: Generale, statistiche e difese, risorse, Ispirazione eroica, vita e morte, realtime e qualifica con checkpoint A e B. |
| [v0.5.2](https://github.com/ImJstNickDev/Grimoria/milestone/20) | Rest & Recovery · Riposi, effetti operativi, punto focale del ritratto e navigazione della scheda. |
| [v0.5.3](https://github.com/ImJstNickDev/Grimoria/milestone/21) | Diretta individuale, Libreria, Inventario narrativo, richieste e Chat privata. |
| [v0.5.4](https://github.com/ImJstNickDev/Grimoria/milestone/22) | Sequenze narrative, media autorizzati e riproduzione sincronizzata. |
| [v0.5.5](https://github.com/ImJstNickDev/Grimoria/milestone/23) | Narrative Engine · Esperienze interattive, runtime e simulazioni private. |
| [v0.5.8](https://github.com/ImJstNickDev/Grimoria/milestone/26) | Combat & Encounters · Incontri, iniziativa, turni ed effetti. |
| [v0.5.9](https://github.com/ImJstNickDev/Grimoria/milestone/27) | Declarative Rules Foundation · Regole dei pack, scelte persistenti e qualifica del corpus. |
| [v0.5.10](https://github.com/ImJstNickDev/Grimoria/milestone/28) | Magic & Conditions · Lancio, risoluzioni fisiche, concentrazione, condizioni e audit del dominio. |
| [v0.5.7](https://github.com/ImJstNickDev/Grimoria/milestone/25) | Inventory & Economy · Beni fisici, transazioni e assegnazioni narrative. |
| [v0.5.6](https://github.com/ImJstNickDev/Grimoria/milestone/24) | Narrative Studio · Editor Blocchi e Nodi, preset, modelli e debug visuale. |
| [v0.6](https://github.com/ImJstNickDev/Grimoria/milestone/6) | Director, scene, Preview/Program, Take e Cue multi-modulo; integra Live/RTDungeon già disponibili. |
| [v0.7](https://github.com/ImJstNickDev/Grimoria/milestone/7) | Audio adattivo, motore a grafo, editor e routing. |
| [v0.8](https://github.com/ImJstNickDev/Grimoria/milestone/8) | Mappe, movimento, visibilità, token e incantesimi sul VTT. |
| [v0.9](https://github.com/ImJstNickDev/Grimoria/milestone/9) | Studio desktop, Local Bridge e OBS. |
| [v1.0](https://github.com/ImJstNickDev/Grimoria/milestone/10) | Qualifica integrata, installazione, aggiornamento e ripristino. |

## Come mantenere questi file

- I requisiti espliciti di Nico e le decisioni successive della conversazione guidano l'implementazione. Le soluzioni tecniche proposte restano ipotesi finché una decisione o una prova le consolida.
- Quando Nico cambia una scelta, modificare il passaggio pertinente e i riferimenti che ne dipendono. Tenere un'unica descrizione corrente per argomento. Aggiornare qui il punto di ripresa quando cambia la domanda attiva.
- Durante la progettazione, raccogliere le domande tecniche nel documento di dominio. Portare a Nico le scelte che cambiano l'esperienza del tavolo. Quando si passa all'implementazione, tradurre il lavoro approvato in issue e milestone seguendo il contratto di release.
