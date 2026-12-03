# Delega in Grimoria

Dimensiona il gruppo in base ai compiti indipendenti disponibili. Per ogni incarico scegli un livello di ragionamento proporzionato al lavoro.

- Usa `low` per ricognizioni mirate, verifiche ripetibili e modifiche meccaniche.
- Usa `medium` per implementare funzionalità con un contratto definito e per i relativi test.
- Usa `high` per decisioni che attraversano più moduli, revisioni dei permessi e problemi di concorrenza o sincronizzazione realtime.
- Riserva i livelli superiori, incluso `ultra`, a singoli problemi per i quali puoi indicare una difficoltà concreta che giustifichi lo sforzo.

Quando più agenti modificano il codice, assegna a ciascuno un ambito distinto e verifica insieme i cambiamenti che condividono contratti o dati.

## Ripresa della progettazione

Parti da [docs/README.md](docs/README.md) per lo stato corrente e segui i rimandi al dominio interessato. Quando Nico prende o modifica una decisione, aggiorna sul posto la specifica pertinente e il punto di ripresa. Mantieni riconoscibili le proposte ancora da validare.

Per componenti, token e navigazione, consulta il [design system Arcane Editorial](docs/design-system.md). Per le superfici di gioco, segui la [specifica RPG Companion](docs/game-ui-design.md) e registra le approvazioni esplicite dei checkpoint nella relativa issue di qualifica. Per Character Runtime usa [#413](https://github.com/ImJstNickDev/Grimoria/issues/413).

Per il ciclo v0.5.x consulta il [contratto Session Cycle](docs/session-cycle-v05.md). Le decisioni approvate guidano l’implementazione. Selezionare soltanto la milestone numerica concordata; il resto rimane nella pool e non va anticipato o chiuso. Non implementare automaticamente l’intero ciclo in una sola release. Aggiornare le specifiche e il registro di copertura insieme alle implementazioni.

Nelle specifiche e negli esempi indica chi conduce il gioco con il ruolo «Il Dungeon Master».

Durante la progettazione, raccogli le decisioni aperte che richiedono il punto di vista del tavolo e chiedile insieme in un unico messaggio numerato. Accorpa quelle correlate e indica una proposta concreta quando facilita la risposta.
