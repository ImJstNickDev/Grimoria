# Contratti HTTP di Grimoria

`GET /api/v1/status` permette ai client web e desktop di verificare che l’API risponda e di leggere i metadati della build. La risposta di successo usa HTTP 200 e `Cache-Control: no-store`. L’endpoint risponde anche durante l’indisponibilità di PostgreSQL. Gli esempi sintetici di successo ed errore sono nella [fixture v1](status-v1.json), verificata dai test Rust e TypeScript.

| Campo | Significato |
| --- | --- |
| `protocolVersion` | Intero positivo senza segno a 32 bit. Per questo contratto vale `1`. |
| `correlationId` | Identificatore opaco della richiesta, emesso dal server e riportato anche negli errori. |
| `release.version` | Versione del rilascio del server. |
| `release.revision` | Identificatore della revisione usata per la build. |
| `error.code` | Codice dell’errore utilizzabile per decisioni applicative. |
| `error.message` | Descrizione diagnostica dell’errore. |

Il corpo di una risposta di successo contiene `release`. Una risposta di errore dell’API indica il problema con lo stato HTTP e contiene `error`. Ogni risposta usa uno solo dei due campi. I campi testuali richiesti contengono almeno un carattere diverso dallo spazio bianco. I client v1 ignorano eventuali campi aggiuntivi. Un metodo non supportato sull’endpoint produce HTTP 405 con codice `method_not_allowed`. Un percorso API sconosciuto produce HTTP 404 con codice `not_found`.

Il client riconosce una versione sconosciuta prima di interpretare i campi specifici di v1. Un identificatore di versione assente o invalido, oppure un corpo v1 che viola il contratto, produce lo stato di risposta malformata.

Il [contratto Content Pack v1](compendium/README.md) definisce i dati accettati dall’importazione dei manuali e dall’editor homebrew.

Il [registro delle regole in gioco](rules/README.md) documenta la copertura, le fonti e le prove delle meccaniche del ciclo di sessione.
