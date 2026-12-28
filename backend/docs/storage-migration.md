# Podatkovne shrambe

PostgreSQL hrani uporabnike, seje, pravice, merilna mesta, uvoze, račune in pripravljena poročila. InfluxDB hrani surove intervalne meritve in njihove različice. Docker postavitev in arhitektura sta popisani v [mapi podatkovnih shramb](../../database/README.md).

Uvoz dobi novo številko iz PostgreSQL sekvence. Rust zapiše vse pakete v InfluxDB in v isti PostgreSQL transakciji potrdi različico, časovni obseg registrov in stanje uvoza. Če operacija odpove, številka ostane neobjavljena. Pred vsakim branjem Rust v PostgreSQL preveri dostop in zajame seznam potrjenih različic. Med popravki uporabi zadnjo potrjeno vrednost za vsak register in čas. Predpomnilnik ločuje različice meritev.

V lokalnem okolju je bilo pred preklopom preverjenih 428.352 demonstracijskih odčitkov. V PostgreSQL sta bila prenesena dva naročnika, dve merilni mesti in 138 zapisov uvozov. Obstoječi varnostni arhivi so v lokalni mapi `backups/`. Objava na strežniku uporablja [produkcijski postopek](../../deploy/README.md).
