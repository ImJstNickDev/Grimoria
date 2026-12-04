# Conversione e copertura del Compendium

Il CLI `grimoria-compendium` converte e verifica i pack offline con il validatore di schema e relazioni di Grimoria. La build pubblica include una fonte e un inventario sintetici. Le sorgenti, gli adattatori specifici dei manuali, i pack del tavolo e i rapporti dettagliati risiedono nel repository locale dei manuali.

```sh
cargo build -p grimoria-compendium --bin grimoria-compendium
cli=target/debug/grimoria-compendium
dir=$(mktemp -d)
"$cli" convert contracts/compendium/fixtures/synthetic-import.json "$dir/pack.json"
"$cli" validate "$dir/pack.json"
"$cli" audit contracts/compendium/fixtures/synthetic-inventory.json "$dir/pack.json" "$dir/report.json"
```

## Interfaccia degli adattatori

Un adattatore locale legge la propria sorgente e scrive un candidato JSON nel formato canonico `{ "manifest": {…}, "entries": […] }`. Deve fermarsi se un campo o una voce non ha una mappatura, oppure registrare la voce con una motivazione nell’inventario come caso manuale o non supportato. Il CLI riceve il candidato e pubblica il pack all'indirizzo di destinazione dopo la validazione.

```sh
grimoria-compendium adapt canonical candidate.json pack.json
grimoria-compendium validate pack.json
grimoria-compendium validate pack.zip dependencies.json
```

Per riprodurre le verifiche di un manuale, conservare privatamente la revisione della sorgente, la configurazione dell’adattatore, l’inventario atteso e le versioni esatte delle dipendenze fornite. L'inventario deve essere ricavato dalla sorgente o da una sua distinta indipendente, prima di confrontarlo con la conversione.

L’adattatore di riferimento del comando `convert` legge `release` e `records`. Per ogni record costruisce l’identità canonica `category.sourceId.key`, mappa `texts` nelle traduzioni, `attributes` nei dati di categoria e `links` nelle relazioni. Un campo privo di mappatura genera un diagnostico con il percorso JSON Pointer nella sorgente. La conversione non scrive il file di destinazione quando produce diagnostici.

Il parametro finale facoltativo `dependencies.json` è un array di pack canonici necessari per riprodurre il contesto di validazione. Fornire le versioni esatte dalla radice alle dipendenze transitive. Ogni relazione può usare le voci del proprio pack e delle dipendenze che dichiara direttamente. I comandi `validate` e `audit` verificano anche i file e gli hash degli asset nei pack ZIP. Per installare un pack con asset, usare lo ZIP.

## Inventario e rapporto locale

L'inventario contiene `source`, `available`, `entries` e, facoltativamente, `categories`. Ogni voce dichiara `id`, `kind`, le `languages` attese e può specificare `disposition` (`required`, `unsupported` o `manual`) e `note`. `categories` permette di registrare una categoria attesa anche quando l’inventario non dispone ancora delle sue voci.

```sh
grimoria-compendium audit inventory.json pack.json report.json dependencies.json
grimoria-compendium audit unavailable-inventory.json - report.json
```

Il secondo comando registra un esito riproducibile con `available: false`, anche prima di ottenere la fonte. Con fonte disponibile, l’audit confronta identificativi, categorie e lingue attese. Il rapporto riporta la release verificata, gli esiti per voce, i conteggi per categoria e i diagnostici di validazione, inclusi i riferimenti irrisolti. L’esito è `complete` (codice 0), `source_unavailable` o `incomplete` (codice 2). Una riga può indicare `unsupported_entry`, `manual_review`, `missing_entry`, `unexpected_entry` oppure `missing_translation` con le lingue mancanti. Gli errori di comando, inventario o scrittura escono con codice 1 e diagnostici JSON su stderr.

## Importare una capacità composta

Il pack sintetico Atelier include una classe, il privilegio acquisibile, la risorsa per attivarlo e uno scudo con un bonus proprio. Verifica l’intero documento prima dell’installazione. Una versione sconosciuta del contratto, un operatore non supportato e una categoria incoerente generano errori di importazione. La pubblicazione Homebrew e l’uso in campagna seguono le autorizzazioni ordinarie. [Fixture Atelier](../rules/fixtures/resonance.json) · [Esempio e comandi di verifica](../../docs/declarative-rules-engine.md#provare-una-nuova-capacità)
