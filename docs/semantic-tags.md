# Categorie semantiche degli oggetti

Un predicato di equipaggiamento riceve gli esemplari equipaggiati della scheda e ne consulta il profilo fissato da Inventory. Due scudi possono soddisfare lo stesso requisito e dare bonus alla CA differenti. La competenza viene dal personaggio. Le cariche, la sintonia e l’identificazione appartengono all’esemplare. Il registro versionato è condiviso dall’importatore e dal resolver di Inventory. [Registro semantico v1](../contracts/rules/semantic-tags.v1.json)

| Identificatore v1 | Origine autorevole |
| --- | --- |
| `grimoria:equipment/shield`, `grimoria:equipment/armor`, `grimoria:equipment/weapon` | Categoria della voce base, anche per un oggetto magico con riferimento `base.target`. |
| `grimoria:armor/light`, `grimoria:armor/medium`, `grimoria:armor/heavy` | Categoria dell’armatura base. |
| `grimoria:equipment/magical` | Voce di categoria `magic-item`. |
| `grimoria:material/silver`, `grimoria:material/adamantine` | Appartenenza dichiarata in `data.semanticTags`. |

Il profilo riusa `kind`, `data` e la singola composizione `base.target` del Compendium. Alla creazione di un esemplare, Inventory conserva i dati risolti e l’identità della base in `baseKind`, `baseData`, `baseReleaseId` e `baseEntryId`. Il resolver segue la relazione già fissata alla release dipendente. Per dare +3 alla CA a uno scudo usare `kind: "shield"` e `data.armorBonus: 3`. La categoria individua il pezzo e il valore entra una volta nella derivazione della CA secondo le regole di equipaggiamento. La relazione `equivalentTo` conserva la propria funzione di equivalenza tra voci.

## Categorie del pack

Il nome contiene il namespace, i due punti e un percorso con almeno due segmenti. Il namespace personalizzato coincide con l’identificatore del pack. Una voce `rule` definisce per esempio `data.semanticCategory = "demo.atelier:material/bronze"`. Gli oggetti della stessa release possono includere il nome in `data.semanticTags`. La voce ha una propria revisione e le traduzioni abituali. La v1 permette la composizione attraverso la base versionata e l’uso delle categorie comuni in pack indipendenti. Le inclusioni arbitrarie tra categorie e le estensioni di namespace di terzi restano fuori dal formato v1.

L’importatore rifiuta nomi non definiti, namespace occupati, definizioni duplicate e appartenenze incompatibili con i campi derivati. Per gli oggetti trascritti senza manifest sono disponibili le categorie comuni. Il campo storico `data.tags` continua a contenere le etichette originarie delle fonti. I predicati usano i dati meccanici autorizzati lato server. Le proiezioni di un oggetto riservato e delle cause di indisponibilità seguono i permessi di campagna.

Il namespace `official.*` è riservato ai pack importati dall’Owner. Per sostituire una vecchia release Homebrew con questo prefisso, rimuovila dalla selezione e ripubblica le varianti con un identificatore del tavolo. Le definizioni storiche e i riferimenti già acquisiti restano archiviati con la loro provenienza.

In **Compendium → Manuali della campagna**, Il Dungeon Master può verificare se una vecchia release Homebrew nel namespace riservato è ancora selezionata o compare nelle schede, negli inventari o nell’incontro attivi. In questi casi la campagna sospende le operazioni meccaniche e conserva la consultazione delle schede, dei manuali e dello storico.

Rimuovi o sostituisci le release segnalate. La selezione aggiornata vale per le nuove acquisizioni. Controlla a parte i riferimenti conservati dalle schede esistenti. Se una scheda deve uscire dal gioco, Il Dungeon Master può archiviarla dal pannello **Stato e avanzamento** quando figura tra quelle da verificare. Se la verifica segnala un incontro attivo, concludi la sessione per conservarlo nello storico. Riapri **Manuali della campagna** per controllare che le segnalazioni siano state risolte.

## Esempio verificabile

La fixture Atelier contiene uno scudo di bronzo con bonus +3, una categoria locale, una risorsa e una classe che acquisisce un privilegio. Per provarla offline eseguire il comando dal repository. [Pack sintetico completo](../contracts/rules/fixtures/resonance.json)

```sh
cargo run --locked -p grimoria-compendium --bin grimoria-compendium -- validate contracts/rules/fixtures/resonance.json
```

Per una campagna di prova, l’Owner installa il pack e Il Dungeon Master seleziona quella release nelle impostazioni del Compendium. Nell’editor Homebrew usare la categoria Scudo e il campo Bonus alla classe armatura per creare un altro esemplare. Il predicato `equippedTag` osserva il cambiamento quando Inventory conferma l’equipaggiamento. Un esemplare nello zaino resta disponibile tra i beni posseduti.

## Focus e materiali

Una fonte elenca le categorie utilizzabili in `castPolicy.focusTags` o nella concessione dell’incantesimo. I tag condivisi comprendono focus arcano, druidico, sacro, strumento musicale e utensili. Una borsa delle componenti equipaggiata sostituisce i materiali ordinari quando la fonte lo permette. Per un componente con costo il server risolve il riferimento del materiale e la sua valuta. Un valore o una circostanza sconosciuti richiedono un’attestazione. Il consumo riguarda la quantità dell’istanza selezionata.

Un oggetto Homebrew può dichiarare `grimoria:focus/arcane`. Dopo l’importazione e l’acquisizione, il giocatore può equipaggiarlo e sceglierlo per il lancio con una fonte compatibile. Quando la fonte richiede un particolare strumento, l’anteprima distingue addestramento documentato e uso attestato al tavolo. Le proiezioni usano i beni visibili all’attore. [Esempio completo](../contracts/rules/fixtures/glasswork.json) · [Categorie registrate](../contracts/rules/semantic-tags.v1.json)
