# Selitev shramb Elektrarne

Lokalne storitve so v enem projektu `besolar-dev`. Ukaz `./dev storage` zažene PostgreSQL, InfluxDB in Grafano. Pri prvem zagonu ustvari lokalna gesla in žetone v `backend/.env.storage`. Grafana prikazuje sintetične podatke. Lokalni MySQL je v času prehoda vir podatkov za Rust in aplikacijo.

## Lokalni preizkus prenosa

`./dev storage` pri prvem zagonu PostgreSQL na praznem volumnu izvede [začetno shemo](../migrations-postgres/0001_relational.sql). `python3 deploy/copy-relational-to-postgres.py` prenese transakcijsko usklajen posnetek relacijskih tabel iz lokalnega MySQL v prazno ciljno shemo. Po uvozu primerja število vrstic in pripravi nadaljevanje številčenja ID-jev. Če so v cilju že vrstice, ustavi transakcijo.

`python3 deploy/backfill-demo-influx.py` vpiše odčitke demonstracijskih merilnih mest v `elektrarna_measurements`. Začetni posnetek uporablja različico 1. Po vsakem paketu skripta primerja vse zapise po dnevih, vključno z ID-jem, registrom, UTC časom, izvornim časom, natančno decimalko in kakovostjo. Za migracijo zasebnih mest ter popravkov po preklopu potrebujemo še pot za avtorizacijo in potrjevanje različic.

V lokalnem okolju se je ujemalo 428.352 demonstracijskih odčitkov. Po ponovnem zagonu InfluxDB sta ponovljena vpis in primerjava dveh izbranih dni uspela. V PostgreSQL smo prenesli dva naročnika, dve merilni mesti in 138 zapisov uvozov. Druge relacijske tabele izvornega posnetka so bile prazne. V začasni PostgreSQL bazi smo preverili ponovljiv prenos, zavrnitev vpisa v že napolnjene tabele in povrnitev celotne transakcije ob napaki sredi uvoza.

## Ciljna postavitev

- PostgreSQL hrani uporabnike, seje, pravice, merilna mesta, povezave in stanje uvozov, račune, cenike, metapodatke poročil ter vrsto za zanesljivo objavo meritev.
- InfluxDB hrani surove 15-minutne časovne vrste, popravke odčitkov in po potrebi obnovljive agregate. Zapis vsebuje notranji ID merilnega mesta, register, UTC konec intervala, izvorno oznako časa, točno decimalno vrednost, kakovost, izvor in različico. Približek vrednosti je namenjen grafu.
- Rust preveri pravice v PostgreSQL ter bere meritve iz InfluxDB za analize, finance in poročila. Grafana za operativno spremljanje dostopa do omejenega nabora podatkov. Redis je predpomnilnik, vezan na različico podatkov.
- PostgreSQL zabeleži prejeti paket in njegov napredek. Objavo v InfluxDB je mogoče varno ponoviti. Napredek uvoza se potrdi šele po uspešnem zapisu vseh meritev paketa.

## Preklop

1. Obnovimo MySQL iz varnostne kopije ter zabeležimo število vrstic in odčitek po merilnem mestu in registru. Stari volumen InfluxDB ostane ločen arhiv zaradi napake WAL. Svež razvojni volumen je namenjen preverjanju.
2. Pripravimo PostgreSQL migracije in prenesemo relacijske tabele z ohranjenimi ID-ji, vezmi, decimalnimi vrednostmi in časovnimi oznakami. Prenesemo Rustove poizvedbe, SQLx in prijavno shrambo Better Auth ter preverimo vse poti prijave, uvoza, računov in poročil.
3. V InfluxDB prenesemo zgodovinske meritve v ponovljivih paketih. Primerjamo število, čas in vse decimalke. Preizkusimo pozne popravke, natančne izvoze, finančne rezultate, prehoda poletnega časa, ponovno pošiljanje po izpadu in večletne poizvedbe. Izbiro produkcijske izdaje InfluxDB potrdimo po preizkusu obnove in obremenitve.
4. Dohitimo nove uvoze, preklopimo zapis in branje ter preverimo obnovitev in pot za povratek. MySQL umaknemo iz Compose šele po potrjenem preklopu. Varnostno kopijo ohranimo za obnovo.
