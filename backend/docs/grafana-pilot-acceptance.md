# Sprejemni preizkus Grafane in Elektrarna Lite

Uporabi ločen lokalni pilot in merilno mesto `pilot-1`. V [navodilih pilota](../../deploy/influx-pilot/README.md) sta opisana zagon in nalaganje sintetičnih operativnih dogodkov. Dnevne meritve naloži in preveri z ukazoma `seed` in `verify-native` v primeru `influx_pilot`, pri vsakem z ustreznima datumoma `--from` in `--to`.

## Kontrolni primeri

| Primer | Pričakovani rezultat |
|---|---|
| 18. junij 2026 | 96 pričakovanih intervalov in 95 skupnih uporabnih intervalov prevzema in oddaje. Od 10.00 do 10.15 manjka prevzem. Pri oddaji od 12.00 do 12.15 je oznaka kakovosti, vrednost pa ostane vidna. Neveljavni odčitek moči od 18.15 do 18.30 je izločen iz grafa moči. Veljavna nočna ničla ostane meritev. |
| Konica in vsote 18. junija | Najvišja veljavna povprečna intervalna moč je 1,372000000000000004 kW med 20.45 in 21.00 po lokalnem času. Grafana za prikaz uporablja približek. Rust iz 95 skupnih intervalov izračuna natančni neto prevzem 10,533000000000000095 kWh. |
| Pomladni premik ure, 29. marec 2026 | 92 intervalov. Po prikazu lokalne ure 01.45 sledi 03.00. |
| Jesenski premik ure, 25. oktober 2026 | 100 intervalov. Ponovljena lokalna ura 02.00–03.00 ima dva različna odmika od UTC. Oba sklopa ostaneta ločena. |
| Dan brez meritev | Seštevki in konica so prazni. Pokritost je 0 %, če je izbrano veljavno dnevno okno. |
| Dvojni vpis operativnih dogodkov | Ostane šest dogodkov. Zadnji poskus je ob 22.35 UTC s statusom napake, zadnji uvoz z odčitki ob 22.05 UTC, zadnji odčitek pa ob 22.00 UTC. |

Prikaza uporabljata konec intervala v UTC kot skupno identiteto. Meja poizvedbe je `začetek < konec_intervala <= konec`. [Pogodba meritev](measurement-contract.md)

## Rezultati lokalnega pregleda

- Grafana 13.3.2 je s podatkovnim virom InfluxDB 3.12.4 prek `/api/ds/query` uspešno izvedla vseh osem poizvedb dnevnega pregleda za dneve z 92, 96 in 100 intervali. Na kontrolni dan je vrnila 98,9583 % pokritih energijskih intervalov. Popravek uporablja polje `rawSql`, ki ga Grafana zahteva za te poizvedbe.
- Po dveh vpisih operativnega vzorca je Grafana uspešno izvedla vseh sedem poizvedb nadzorne plošče. Vrnila je šest dogodkov, pričakovane čase, zamik 35 minut in zadnje stanje »Napaka«.
- Uspešni so bili frontend testi, Rustovi testi in izolirani MySQL integracijski preizkus uvoza CSV z zadnjim praznim dnem. Njegov rezultat je vrnil datum zadnjega uporabnega odčitka.
- Pri lokalnem preizkusu v Chromiumu smo potrdili izbiro skupine s tipkovnico v pregledu obdobja pri širini 1440 px. V dnevnem pregledu pri širini 390 px sta izbiro spremenila tipkovnica in simulirani dotik. Noben prikaz ni povzročil vodoravnega preliva strani. Oba odmika ponovljene ure in obnašanje na fizični napravi preverimo še pri ročnem sprejemu.

Izbira produkcijske izdaje InfluxDB, priklop pravih operativnih dogodkov in odprava napake WAL na prvotnem volumnu ostajajo odprti. [Načrt izvedbe](grafana-swarm-plan.md)

## Nativni prikazi v Grafani

- Dnevni prikaz prek Grafana API-ja vrne 92, 96 oziroma 100 vrstic v tabeli odčitkov. Za 18. junij se časovne oznake prevzema, oddaje in kakovosti ujemajo. Graf moči vključuje iste začetke intervalov. Konica je 1,372 kW ob 20.45 po lokalnem času.
- Primerjava s prejšnjim tednom vrne 96 mest na časovni osi za 18. junij, 95 uporabnih trenutnih vrednosti in 96 primerjalnih. Jesenski dan ohrani 100 trenutnih intervalov, dvoumni lokalni uri pa nimata primerjalnih vrednosti.
- Vzorčni mesečni stroški vrnejo 23,00 €, 3,20 € in −19,80 € za junij, ničelne zneske za julij in prazna polja za avgust. Zneski so izhod Rustovega računskega jedra. [Generator vzorca](../examples/grafana_finance_fixture.rs)
- Vsi trije dashboardi so se izrisali v lokalnem Chromiumu pri širinah 1440 in 390 px. Poizvedbe in poravnavo časovnih oznak smo preverili prek Grafana API-ja. Preizkus izrisa ni vključeval fizične naprave ali uporabniškega testa.
