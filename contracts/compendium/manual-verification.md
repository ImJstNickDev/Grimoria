# Qualifica sintetica dei contratti dei manuali

Il Lantern Atlas e le sue varianti sono pack inventati. Le prove installano release nel catalogo su PostgreSQL, attivano le release in una campagna 2024 e interrogano ricerca e dettagli come giocatore. La qualifica dei manuali reali usa inventari e rapporti riproducibili nel repository locale dei manuali. [Procedura di conversione e copertura](import.md)

| Issue | Prova pubblica |
| --- | --- |
| [#67](https://github.com/ImJstNickDev/Grimoria/issues/67) | Due audit della stessa fonte sintetica producono rapporti identici. Le altre prove distinguono fonte indisponibile, voce non supportata, intervento manuale e traduzione mancante, e impediscono la qualifica con riferimenti irrisolti. |
| [#69](https://github.com/ImJstNickDev/Grimoria/issues/69) | Una classe espone privilegi al primo livello e una concessione di magia al secondo. Specie e background risolvono tratto ed equipaggiamento. L'incantesimo rimanda alla classe nella release attiva. |
| [#70](https://github.com/ImJstNickDev/Grimoria/issues/70) | Una regola rimanda a un oggetto e a una creatura. Dopo il cambio di release, la scheda che ha fissato la revisione precedente può recuperare ancora l'oggetto con le cariche originali. |
| [#71](https://github.com/ImJstNickDev/Grimoria/issues/71) | La creatura trovata in ricerca espone dalla revisione attiva un'azione il cui dettaglio è consultabile. |
| [#72](https://github.com/ImJstNickDev/Grimoria/issues/72) | Una sottoclasse di un supplemento 2014 è consultabile in campagna 2024. La classe di origine e il privilegio della progressione appartengono alla precisa release 2024 dichiarata come dipendenza. |
| [#73](https://github.com/ImJstNickDev/Grimoria/issues/73) | Un'opzione supplementare conserva un prerequisito con riferimento alla classe e una concessione con riferimento al privilegio. |
| [#74](https://github.com/ImJstNickDev/Grimoria/issues/74) | La ricerca restituisce creature omonime con fonti, identificativi, release e blocchi di statistiche distinti. |
| [#75](https://github.com/ImJstNickDev/Grimoria/issues/75) | Una tabella conserva l'ordine delle righe e il riferimento all'oggetto recuperabile nel catalogo. |
| [#76](https://github.com/ImJstNickDev/Grimoria/issues/76) | Una classe rimanda alla progressione del proprio supplemento che, a sua volta, punta a una risorsa della release dichiarata come dipendenza. |
| [#77](https://github.com/ImJstNickDev/Grimoria/issues/77) | Una creatura variante e un lignaggio omonimo conservano benefici o statistiche specifici e il riferimento versionato alla rispettiva voce d'origine. |
| [#78](https://github.com/ImJstNickDev/Grimoria/issues/78) | Un talento supplementare conserva prerequisiti tipizzati di livello e caratteristica, la propria revisione e un riferimento alla revisione esatta della classe richiesta. |

Dalla radice del progetto, eseguire le prove del convertitore e del rapporto con `cargo test --locked -p grimoria-compendium --test import_cli`. Con `DATABASE_URL` configurato per PostgreSQL 18 e un ruolo che può creare i database di test, eseguire gli scenari di campagna con `cargo test --locked -p grimoria-server --test catalog_browse manuals:: -- --ignored`.
