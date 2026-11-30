# Grimoria · specifiche e roadmap

Nico (ImJstNickDev) e il Dungeon Master stanno progettando la piattaforma per il loro gruppo. Il caso principale è il tavolo in presenza, con un tablet per giocatore e la postazione di regia del DM. Gli stessi client devono permettere anche la partecipazione da remoto al server del gruppo. Questo orienta due scelte pratiche: in sala il mix comune può uscire da una sola cassa e ciascun tablet riceve la vista del proprio personaggio. Codex cura implementazione e flusso di sviluppo. Il sistema viene sviluppato nel repository pubblico Grimoria.

## Dove riprendere

Le fondamenta della [v0.1](https://github.com/ImJstNickDev/Grimoria/milestone/1) sono integrate in `main`. Comprendono il server, il client condiviso, Studio con Electron e il collaudo del runtime. Con la chiusura delle ultime issue, la [pipeline di pubblicazione](pubblicazione.md) prepara `v0.1.0` a partire dal commit verificato. Il prossimo ambito è la [v0.2](https://github.com/ImJstNickDev/Grimoria/milestone/2), dedicata a Platform Core, autorizzazioni, PWA e realtime. Le prove al tavolo inizieranno quando il gruppo giudicherà il sistema pronto.

| Per lavorare su | Leggi | Contratto che attraversa più moduli |
| --- | --- | --- |
| Studio v0.1, launcher e pacchetti desktop | [Grimoria Studio](studio.md) | Launcher locale, client web condiviso e separazione delle API native. |
| Account, campagne, realtime, piattaforme client, integrazione OBS | [Architettura](architettura.md) | Il server valida i comandi e costruisce la vista autorizzata per ciascun destinatario. |
| Manuali, homebrew, regole, scelta e progressione del personaggio | [Compendium e builder](compendium.md) | La scheda deve poter risalire al contenuto e alla versione effettivamente scelti. |
| RTDungeon, scheda in partita, VTT, regia, audio e presentazioni | [Sessione di gioco](sessione.md) | Il DM decide cosa entra in diretta, chi lo riceve e cosa può modificare il giocatore. |
| Repository, issue, milestone, PR, pubblicazione e Compose di produzione | [Sviluppo e release](sviluppo-e-release.md) | Il sistema deve poter essere costruito e distribuito pubblicamente tenendo privati i dati dei manuali. |

## Dipendenze per lo sviluppo

L’ordine operativo è tracciato nelle [milestone GitHub](https://github.com/ImJstNickDev/Grimoria/milestones). Ogni issue descrive il motivo, il comportamento da implementare e i criteri di accettazione.

| Versione | Risultato previsto |
| --- | --- |
| [v0.1](https://github.com/ImJstNickDev/Grimoria/milestone/1) | Fondamenta distribuibili, prova del runtime desktop e pipeline di rilascio. |
| [v0.2](https://github.com/ImJstNickDev/Grimoria/milestone/2) | Platform Core, autorizzazioni, PWA e realtime. |
| [v0.3](https://github.com/ImJstNickDev/Grimoria/milestone/3) | Compendium, dieci manuali, traduzioni e homebrew. |
| [v0.4](https://github.com/ImJstNickDev/Grimoria/milestone/4) | Rules Engine, builder, trascrizione e avanzamento. |
| [v0.5](https://github.com/ImJstNickDev/Grimoria/milestone/5) | Scheda in gioco, inventario, effetti, combattimento e RTDungeon. |
| [v0.6](https://github.com/ImJstNickDev/Grimoria/milestone/6) | Director, Co-DM e presentazioni sincronizzate. |
| [v0.7](https://github.com/ImJstNickDev/Grimoria/milestone/7) | Audio adattivo, motore a grafo, editor e routing. |
| [v0.8](https://github.com/ImJstNickDev/Grimoria/milestone/8) | Mappe, movimento, visibilità, token e incantesimi sul VTT. |
| [v0.9](https://github.com/ImJstNickDev/Grimoria/milestone/9) | Studio desktop, Local Bridge e OBS. |
| [v1.0](https://github.com/ImJstNickDev/Grimoria/milestone/10) | Qualifica integrata, installazione, aggiornamento e ripristino. |

## Come mantenere questi file

- I requisiti espliciti di Nico e le decisioni successive della conversazione guidano l'implementazione. Le soluzioni tecniche proposte restano ipotesi finché una decisione o una prova le consolida.
- Quando Nico cambia una scelta, modificare il passaggio pertinente e i riferimenti che ne dipendono. Tenere un'unica descrizione corrente per argomento. Aggiornare qui il punto di ripresa quando cambia la domanda attiva.
- Durante la progettazione, raccogliere le domande tecniche nel documento di dominio. Portare a Nico le scelte che cambiano l'esperienza del tavolo. Quando si passa all'implementazione, tradurre il lavoro approvato in issue e milestone seguendo il contratto di release.
