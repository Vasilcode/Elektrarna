# Elektrarna.si · Grafana in dnevni pregled

## Cilj prvega kroga

Na istem sintetičnem dnevu pripravimo interni pregled Grafane in primerljiv dnevni pregled v Elektrarna Lite. Uporabnik razbere prevzem, oddajo, najvišjo povprečno intervalno moč in popolnost meritev. Operativna nadzorna plošča ekipi pokaže stanje uvoza na ločenih sintetičnih dogodkih. Trenutni lokalni pilot ima en vzorčni števec, Grafana pa še nima produkcijskega vira operativnih dogodkov.

Izhodišča so [razvojni načrt](elektrarna-si-roadmap.md), [podatkovna pogodba](measurement-contract.md), [pogodba obeh virov](measurement-source-contract.md) in [lokalni pilot](../../deploy/influx-pilot/README.md).

## Ekipe in lastništvo

| Ekipa | Model in prva naloga | Rezultat |
|---|---|---|
| Grafana · dnevne meritve | DeepSeek Flash izboljša `deploy/influx-pilot/dashboards/meter.json`. | Usklajena časovna os, energija in moč v ločenih enotah, jasna konica ter vidne vrzeli. |
| Grafana · stanje uvozov | Flint izdela `deploy/influx-pilot/dashboards/import-operations.json`. | Zadnja meritev, zadnji uspešen uvoz, zamik ter stanja uspeh, napaka in prazno obdobje. |
| Grafana · testni operativni dogodki | Hy4 Flash pripravi `deploy/influx-pilot/fixtures/import-operations.lp`. | Ponovljivi sintetični dogodki za operativni pregled. |
| InfluxDB · vzdržljivost | Iceman ločeno preveri obnašanje pri ponovnem zagonu in napaki WAL. | Rezultat s točno različico, postopkom in mejo ugotovitve. |
| Izračuni · ujemanje | MiMo Flash preveri SQL, natančne vrednosti ter pomladni in jesenski premik ure. | Kontrolna matrika z dokazljivimi pričakovanji za ničlo, vrzel, oznako in konico. |
| Elektrarna Lite · prikaz dneva | Muse Ember dodela obstoječi `measurement-chart.svelte`. | Dostopna izbira intervala z miško, dotikom in tipkovnico ter jasni enoti. |
| Grafana · dostopnost prikaza | Nemotron Lightning pregleda razporeditev, oznake, barve, tipografijo in prazna stanja. | Ugotovitve z natančnimi datotekami in merili za uporabniški preizkus. |
| Preverjanje pilota | Nemotron Super VL pripravi kontrolne scenarije Grafana vs. Lite. | Preizkus na istem dnevu, vključno s premikoma ure, brez meritev in z izpadom uvoza. |
| Izbira izdaje InfluxDB | Obstoječa projektna nit poveže večletni preizkus, vzdržljivost in izid izbire izdaje. | Naslednji izvedljiv preizkus z jasnim pogojem za preklop. |
| Prvi uvoz in finančne odločitve | Obstoječa projektna nit vodi pot od prve meritve do rezultata v Lite in nadaljevanja v Finance. | Merila za novinca in odločitev, katere prikaze prenesti v aplikacijo. |
| Integracija in neodvisni pregled | Glavna nit integrira spremembe. Dva podagenta Codex neodvisno pregledata podatkovno pravilnost ter uporabniški tok. | Pregled sprememb, ponovljiva preverjanja in zapis rezultatov po ekipah. |

## Skupna pogodba za operativni dashboard

Ločena pilotska tabela `import_operations` ima čas dogodka v UTC, oznaki `meter` in `source` ter polja `status`, `latest_reading_ns` (čas konca zadnje meritve v nanosekundah UTC, če je znan) in `readings_count`. Dogodek ima stanje `ok`, `empty` ali `error`. Nabor naj bo ponovljiv za eno sintetično mesto, `pilot-1`, s primeri, kjer je zadnji poskus novejši od zadnje meritve. Čas poskusa, zadnji uspeh in zadnji odčitek se prikažejo ločeno. Pregled izpadov pridobi svoje stanje iz dogodkov. Ob odsotnosti podatkov prikaže prazno stanje.

## Vrstni red integracije

1. **Vzporedna priprava.** Grafana in Lite izboljšata dnevni prikaz. Ekipa za operativni pregled in ekipa za sintetične podatke uporabita isto pogodbo. Vzporedno preverimo WAL, ujemanje odčitkov in dostopnost.
2. **Lokalno preverjanje.** Na sintetičnem dnevu 18. junija preverimo 95 od 96 skupnih uporabnih intervalov, znano vrzel, veljavne ničle, oznako kakovosti in najvišjo povprečno intervalno moč. Za oba premika ure preverimo 92 oziroma 100 intervalov z ustreznimi odmiki. Navadni uporabnik aplikacije ima dostop do svojih meritev prek Rust API-ja. Grafana uporablja ločeno lokalno instanco.
3. **Operativni preizkus.** Na izoliranem viru ponovimo vpis dogodkov uspešnega, praznega in neuspelega uvoza. Dashboard mora jasno razločiti zadnji poskus, zadnji uspeh in zadnji odčitek. Natančno preverimo različice odčitkov pred uporabo dashboarda na resničnih popravkih.
4. **Odločitev za naslednji krog.** Po preverjanju izberemo komponente za prenos v Lite in Pro, dokumentiramo manjkajoče metrike ter določimo naslednji večletni test. Produkcijski dostop Grafane, dodatne metrike in preklop baze sledijo po ustreznih preverjanjih.

## Merila za združitev

| Preverjanje | Kako ugotovimo, da je uspelo |
|---|---|
| Skupna časovna os | Prevzem, oddaja, moč in kakovost se nanašajo na isti 15-minutni interval. Prikaz pojasni začetek in konec intervala. Na jesenski dan sta ponovitvi iste lokalne ure razločljivi po odmiku. |
| Natančnost prikaza | Pri vzorčnem dnevu se ujemajo decimalni seštevki iz Rust API-ja oziroma testnega kalkulatorja, podatki pa imajo prave enote. Najvišja prikazana moč je največja povprečna intervalna moč med veljavnimi zapisi. |
| Kakovost in prazna stanja | Veljavna ničla se vidi kot ničla. Vrzel, neveljaven odčitek in oznaka kakovosti so razločljivi z besedilom ali obliko. Pri praznem dnevu ni izmišljene konice ali seštevka. |
| Uporabnost | Isti interval se da pregledati s tipkovnico, miško in dotikom. Na ozkem zaslonu ostanejo vidni izbrani dan, enote in pomen prikaza. |
| Operativni pregled | Ponovni vpis istega vzorca ohrani število dogodkov. Prazen uvoz nima videza napake. Zadnji poskus s statusom napake ne premakne časa zadnjega uspeha ali zadnjega razpoložljivega odčitka. |
| Reproducibilnost | Svež sintetični pilot omogoči ponovitev testov. Navodila vsebujejo različice, ukaze in pričakovane rezultate. Izid po ponovnem zagonu se zabeleži skupaj s stanjem uporabljenega volumna. |

## Nadaljevanje dela v nitih

Vsaka nit zaključi svojo nalogo z datotekami, preverjanji, rezultati in naslednjo odprto nalogo. Če model doseže omejitev, zabeležimo preostalo delo v isti niti, da ga lahko nadaljujemo. Medtem ostale ekipe izvedejo neodvisno delo. Pri posegih v skupno delovno kopijo ima vsaka datoteka enega lastnika. Sintetični preizkusi uporabljajo ločena okolja.

## Prenova vseh grafov v aplikaciji

| Sklop | Naloga ekipe |
|---|---|
| Dnevni in obdobni pregled | Pregleden prvi pogled v Lite, jasna konica, enote ob vrednosti, skupna izbira intervala z miško, dotikom in tipkovnico. |
| Kakovost in toplotni zemljevid | Stanja razločimo tudi z besedilom ali obliko, med njimi uporabne meritve, prave ničle, vrzeli ter izločene odčitke. |
| Tipičen dan, nočni odjem in zgodovina | Neposredno označimo izmerjeno vrednost, referenco in razpon. Pri izbiri časovne skupine pokažemo izvor in pokritost. |
| Trajanje in konice | Enota kW, jasno označen prag in razlaga, koliko časa ga meritve presegajo. |
| Sezone in finance | Stabilne enote in pomen predznaka, primerljive sezone, razlaga nepopolnosti ter natančna vrednost izbranega stolpca. |
| Grafana in preverjanje | Na sintetičnih podatkih preverimo časovne osi, vrzeli, pragove in primerjave. V aplikaciji preverimo celotno pot od prvega odčitka do podrobnosti in tabele. |

Vsak graf ima naslov, iz katerega je razvidno, kaj meri, izbrano obdobje in oznako enote. Interaktivne kontrole preizkusimo pri 320, 390 in 1440 px, s tipkovnico in dotikom, v svetli in temni temi. Izbrana vrednost je dostopna tudi zunaj risbe grafa. Grafana je referenca za preverjanje prikazov, uporabniške grafe pa izriše SvelteKit z obstoječimi rezultati Rust API-ja. Google prijava sledi po prenovi grafov.

## Naslednji izvedbeni krog

1. **Dnevni profil.** Ekipa za prikaz omogoči izbiro ure s tipkovnico in dotikom. Ob grafu izpiše natančno povprečno moč po smereh in pojasni ure brez uporabnih podatkov.
2. **Nočni pregled.** Ekipa za nočne meritve doda izbiro nočnega okna in berljiv izpis pokritosti, energije ali moči. Pri menjavi strani izbere okno iz trenutnega nabora.
3. **Dostop do meritev.** Ekipa za dostop razširi integracijske kontrole z dvema računoma. Dnevni prikaz, analize in poročila zahtevajo pravico do izbranega mesta. Lokalna Grafana ostane namenjena sintetičnemu viru z obvezno prijavo.
4. **Ponovljiv preizkus Grafane.** Glavna nit doda ukaz za preverjanje nativnih dashboardov prek Grafana API-ja na že zagnanem lokalnem pilotu in zabeleži robne primere. Na koncu preverimo Rust, Svelte, API teste, produkcijsko gradnjo in odziv dashboardov.
