# Razvojni načrt Elektrarna.si

Različica z dne 26. decembra 2026.

Elektrarna.si uporabnika vodi od lastnih meritev do odločitve o računu, urniku porabe ali naložbi. Izračun v evrih mora imeti razvidno obdobje, cenik, pokritost in predpostavke. Uporabnik lahko preveri, od kod so prišle številke.

Že imamo SvelteKit s pogledoma Lite in Pro, Rust API, prijavo in seje, tri poti vnosa podatkov, dnevne in obdobne analize, konice, pokritost, vzorce, sezonske primerjave, energijski saldo in ročne izvoze PDF, CSV in Excel. Te zmožnosti so izhodišče za prenovo. [Dosedanji načrt](section-9-1-plan.md) · [Preverjanje analitike](analytics-validation.md)

## Arhitektura po prenovi

| Sestavni del | Odgovornost |
|---|---|
| SvelteKit | Javna stran, vodeni prvi uvoz, Lite in Pro, dostopni grafi, finance in poročila |
| Rust | Prijavne pravice, uvoz, decimalni izračuni, različice cenikov, poročila in uporabniška obvestila |
| PostgreSQL | Uporabniki, seje, objekti, merilna mesta in pravice, žetoni, računi, ceniki, uvozni dogodki in metapodatki poročil |
| InfluxDB | Časovne vrste intervalnih meritev in po potrebi regenerabilni časovni povzetki ter tehnične metrike |
| Grafana | Interni pregled svežine, kakovosti, zmogljivosti, uvozov in napak. Grafana za operativno spremljanje je dostopna pooblaščeni ekipi. |
| Redis | Predpomnilnik analitike, vezan na različico podatkov in parametre izračuna |
| Docker Compose, Caddy in VPS | Ločene razvojne, testne in produkcijske nastavitve ter vstop na aplikacijo prek HTTPS |

Brskalnik uporablja SvelteKit in Rust API. Rust preveri pravico do merilnega mesta v PostgreSQL, nato pridobi meritve iz InfluxDB. Grafana uporablja ločen dostop samo za branje omejenega nabora podatkov. Uporabniški grafi ostanejo v aplikaciji. [Grafana in dovoljenja virov podatkov](https://grafana.com/docs/grafana/latest/administration/data-source-management/)

Stanje prehoda in vrstni red selitve sta v [načrtu selitve shramb](storage-migration.md).

## 0. Izhodišče in priprava okolij

- Zabeležimo uporabniške poti in API pogodbe, ki jih mora prenova ohraniti. Prijava, uvoz Moj Elektro in CSV, ročni vnos računa, izbira merilnega mesta, analiza ter poročila Lite in Pro.
- Pripravimo ločeno testno okolje, vzorčno bazo, ponovljive teste, različice produkcijskih slik ter varnostno kopijo in vajo obnove obstoječe baze. Objavo na domeni uskladimo z lastnikom domene.
- Zabeležimo porabo pomnilnika, diska in procesorja med običajnim delovanjem, uvozom in PDF izvozom. Zadnji preverjeni predogled je imel približno 1 GiB RAM-a. Velikost okolja za dodatni storitvi določimo po meritvah.
- Zaključek odseka je obnovljiva izhodiščna postavitev in primerjalni rezultat trenutnega MySQL ter Redisa.

## 1. Pilot InfluxDB in izbira izdaje

- Prva izbira za pilot večletnih poizvedb je **InfluxDB 3 Enterprise v preizkusu**. Če komercialna licenca ali upravljana storitev ne ustreza, na istem naboru preverimo **InfluxDB OSS 2.x**. InfluxDB 3 Core je uporaben za lokalni prototip ali krajše operativne poizvedbe. Njegova privzeta omejitev števila datotek pomeni v privzeti postavitvi približno 72 ur na poizvedbo, dejanski obseg je odvisen od uvoza in postavitve datotek. [Izbira izdaje InfluxDB](https://docs.influxdata.com/influxdb3/which-influxdb-3/) · [Omejitev poizvedb Core](https://docs.influxdata.com/influxdb3/core/reference/config-options/)
- Pilot vključuje običajen dan, oba premika ure, mesec, leto in triletno zgodovino. Ponovimo preizkus z veliko testnih meritev ter kombinacijo sočasnih uvozov, grafov, poročil in poizvedb Grafane. Primerjamo čas in porabo virov pri hladnem in toplem predpomnilniku. [Obstoječe merjenje MySQL in Redisa](mysql-redis-benchmark.md)
- Preverimo možnost shranjevanja originalnih vrednosti, poznih popravkov, dolgega izvoza, obnove in odstranjevanja podatkov po merilnem mestu. Izberemo izdajo, način gostovanja, strošek, zmogljivost in pravila hrambe pred selitvijo resničnih meritev.
- Zaključek odseka je dokumentirana odločitev o izdaji in uspešen pilot z obstoječimi poizvedbami.

## 2. Prenova podatkovnega modela in Rust dostopa

- V MySQL uredimo stabilno identiteto merilnega mesta, povezave z objekti in uporabniki, pravice ter vire meritev. Podatke iz CSV in API lahko povežemo z istim fizičnim merilnim mestom na podlagi preverjene identitete. Ob nasprotujočih odčitkih je razviden njihov vir in pravilo izbire.
- V InfluxDB načrtujemo serije za A+, A− in P+ z internim identifikatorjem mesta in registra. Ohranimo konec intervala v UTC, izvorno časovno oznako, vrednost, kakovost, vir in različico odčitka. Zunanje identifikatorje, račune in žetone hranimo v MySQL.
- Vrednosti iz `DECIMAL(40,20)` prenašamo kot točen decimalni zapis, denimo decimalni niz, ki ga Rust pretvori v `BigDecimal`. Za prikaz v Grafani lahko izračunamo približno numerično vrednost. Grafi, obračun in izvozi, ki zahtevajo točnost, se opirajo na točni zapis in Rust. Pri pilotu preizkusimo obseg največjih vrednosti in vseh decimalnih mest. [Trenutna pogodba meritev](measurement-contract.md) · [Tipi polj v InfluxDB 3](https://docs.influxdata.com/influxdb3/core/write-data/best-practices/schema-design/)
- Popravek ima stabilno identiteto in razvidno novejšo različico. Ponovni poskus istega dogodka je varen. Izbor veljavnega odčitka mora biti enak tudi po zakasnitvi, preurejenih dostavah ali obnovi. Pri InfluxDB 3 napisano na isti točki brez spremembe njene identitete ne zagotavlja determinističnega nadomestila. Preizkusimo ločene različice in njihov vpliv na poizvedbe. [Pravila za podvojene točke](https://docs.influxdata.com/influxdb3/enterprise/reference/line-protocol/)
- V Rustu uvedemo skupni dostop do časovnih vrst za MySQL in InfluxDB. Za lokalni dan ohranimo mejo `od < konec_intervala <= do`, časovni pas `Europe/Ljubljana` in 92, 96 oziroma 100 pričakovanih intervalov. Prazni, ničelni, označeni, neveljavni in podvojeni odčitki ohranijo svoje pomene.
- Analize in poročila se opirajo na en objavljen posnetek meritev. Redisove ključe vežemo na vir, različico podatkov in parametre. Povzetki imajo pokritost, časovni izvor in znano različico izračuna.
- Zaključek odseka je zamenljiv vir v Rustu in enak rezultat na kontrolnih primerih za oba vira.

## 3. Grafana in nadzor

- Na testnem okolju povežemo Grafano z InfluxDB in z virom tehničnih metrik. Uredimo različice dashboardov v repozitoriju, interne dostope in poverilnice z najmanjšim potrebnim obsegom.
- Prvi dashboardi pokažejo zadnjo meritev, zadnji uspešen uvoz, pokritost, napake, čakalno vrsto, zamik med bazama in razhajanja. Drugi pokažejo čase odgovorov, napake API-ja, Redis, uspešnost PDF, porabo pomnilnika in prostora.
- Najprej nastavimo interna opozorila ob nedosegljivosti, ponovljenih napakah uvoza, zastarelih podatkih in pomanjkanju prostora. Opozorila strankam dobijo pozneje lastne nastavitve v aplikaciji. [Vir InfluxDB za Grafano](https://grafana.com/docs/grafana/latest/datasources/influxdb/) · [Opozorila za InfluxDB](https://grafana.com/docs/grafana/latest/datasources/influxdb/alerting/)
- Zaključek odseka je preizkus, pri katerem ekipa v Grafani zazna namerno napako testnega uvoza in vidi, kateri podatki imajo zamik.

## 4. Selitev zgodovine in preklop meritev

1. Naredimo preverjeno varnostno kopijo MySQL in vzamemo dosleden posnetek z označeno mejo dogodkov za začetek selitve.
2. Zgodovino prenesemo po časovnih paketih. Zapisujemo napredek, število odčitkov in napake. Postopek lahko varno ponovimo po prekinitvi.
3. Med selitvijo nove uvoze in popravke zabeležimo v trajni čakalni vrsti v MySQL. Zapis dogodka je v isti transakciji kot obstoječi uvoz. Delavec v ozadju jih dostavi v InfluxDB in označi, do katere različice so podatki v obeh bazah potrjeni.
4. Vzporedno primerjamo število odčitkov, točna decimalna polja, pokritost, dnevne in sezonske vsote, konice, finance in izvoze. Preverimo popravljen odčitek, delni izpad, ponovni zagon, pravice dveh računov in nadaljevanje po prekinitvi.
5. Branje iz InfluxDB najprej omogočimo na testu, nato izbranim računom. Branje iz MySQL ostane pot za povratek, dokler sta vira usklajena. Izvoz in poročilo uporabita isto potrjeno različico, tudi če med pripravo pride nov uvoz.
6. Zaključek prehoda je uspešen preizkus povratka in obnove obeh baz. Stare meritve umaknemo šele po potrditvi stabilnosti, pravila hrambe in delujoče obnove. MySQL ostane podatkovna baza za račune, pravice in poslovne podatke.

## 5. Javni vstop, računi in prvi uvoz

- Dodamo javno predstavitev, dostopni demo z označenimi vzorci, pogosta vprašanja, kontakt, prijavo in registracijo. Za uporabnika brez meritev bo naslednje dejanje takoj vidno.
- Vodeni prvi zagon pomaga izbrati Moj Elektro, CSV ali ročni račun. Dodamo slikovna navodila za EIMM in žeton, navodila za pomoč svojca, potrditev dosegljivega obdobja in povezavo do prvega grafa.
- Z dejanskim računom in dovoljenim merilnim mestom preverimo Moj Elektro. Samodejni uvoz dopolni vrzeli od zadnjega potrjenega obdobja tudi po izpadu, ki presega sedem dni. Profil pokaže stanje žetona, zgodovino uvozov, zadnjo uspešno preveritev in zadnji razpoložljivi odčitek.
- Dodamo preimenovanje merilnih mest in privzeto mesto. Dokončamo potrjevanje e-pošte, ponastavitev gesla in Google prijavo na potrjeni domeni. Uredimo kontakt za zasebnost, pravila hrambe ter postopke za odstranitev merilnega mesta, dostop do podatkov in izbris.
- Preverimo tok na telefonu, s tipkovnico in z večjo pisavo. Zaključek je primer, v katerem nov uporabnik samostojno doda podatke in razume prvi rezultat. [Preverjanje dostopnosti W3C](https://www.w3.org/WAI/WCAG22/quickref/) · [Pravice posameznikov](https://commission.europa.eu/law/law-topic/data-protection/information-business-and-organisations/dealing-requests-individuals_en)

## 6. Lite, Pro in finančne odločitve

- Lite ohrani hitro pot do prevzema, oddaje, razlike in jasne razlage pokritosti. Pro združi primerjave, kakovost, toplotni zemljevid, konice, sezonske izračune in finance. Oba pogleda uporabljata isto računsko jedro.
- Prva nadgradnja financ je **shranjen cenik za merilno mesto z zgodovino sprememb cen**. Finance in poročila ga prevzamejo za pravilno obdobje. Povežemo ročno vneseni račun, merilno mesto in ustrezno obdobje ter razložimo razlike.
- Obračun razširimo po postavkah. Energija in odkup, časovni bloki in VT/MT, omrežnina in dogovorjena oziroma presežna moč, fiksne postavke, dajatve in DDV. Pravila veljajo za konkretno obdobje, pogodbo in merilno mesto. Izračun pokaže, katere postavke manjka ali še niso podprte. [Agencija za energijo](https://www.agen-rs.si/prenova-obracunavanja-omreznine)
- Mesečne in sezonske rezultate obdržimo po pravilih izbranega obračuna. Pri netiranju je finančni rezultat vezan na celotno potrjeno obračunsko obdobje. Ločeno prikažemo dejanski račun, izračun in oceno prihranka.
- Prvo priporočilo preizkusi premik izbrane porabe v drug dovoljeni časovni termin. Prikaže izhodišče, scenarij, razliko v evrih, učinek na konice in predpostavke. Naslednji sklop lahko doda napoved računa, proračun in primerjavo ponudb ob potrjenih cenovnih virih.
- Zaključek odseka je ponovljiv kontrolni primer od vhodnih kWh in cenika do razložljive razlike v evrih.

## 7. Poročila in uporabniška obvestila

- PDF, Excel in CSV v Lite oziroma Pro vključijo izbrane razdelke in grafe iz istega posnetka. Cena je vključena, ko obstaja potrjen cenik za obdobje. Naslovnica PDF ostane brez številke, vsebina se začne s stranjo ena.
- Dodamo trajno zgodovino pripravljenih poročil in omejen obseg hrambe. Zgodovina vsebuje posnetek nastavitev ali različic, ki določajo ponovljivost. Priprava in prenos delujeta tudi po ponovnem zagonu storitve.
- Uvedemo mesečni povzetek, izbirno tedensko poročilo in preference dostave po e-pošti. Prva uporabniška opozorila zajamejo iztek žetona, manjkajoč uvoz in potrjena odstopanja pri odjemu. Kasnejši kanali sledijo preizkušenim pravilom in željam uporabnika.
- Zaključek odseka je uspešna priprava, prenos in ponoven prenos poročila ter dostavljeno testno obvestilo brez podvajanja.

## 8. Sončna elektrarna, naprave in simulacije

- Najprej priključimo prvi potrjeni vir izmerjene proizvodnje, denimo razsmernik. Šele s primernimi meritvami dodamo lastno porabo, samooskrbo in energijske tokove baterije. Vreme in tržne cene vključimo, ko je potrjen vir, dovoljen dostop in časovna veljavnost.
- Razširimo simulator prestavljanja porabe na EV, toplotno črpalko, baterijo in novo sončno elektrarno. Pri kombiniranem scenariju se ukrepi izračunajo skupaj. Dodamo naložbo, scenarije cen, stroške in vračilno dobo.
- Interaktivni 3D-prikaz dodamo nad preverjen računski model. Uporabnik lahko spremeni napravo ali urnik ter primerja učinek po letnih časih. Za isti scenarij zagotovimo tudi običajen dostopen prikaz.
- Poznejše integracije po dejanski opremi vključujejo Shelly, Home Assistant, polnilnice in nadaljnje znamke razsmernikov. Primerjava gospodinjstev, družinski in poslovni dostop, ESG ter morebitni plačljivi paketi pridejo na vrsto po potrjenih podatkih in poslovnih pravilih. [Celoten katalog prihodnjih modulov](section-9-1-plan.md#razvojni-katalog-modulov-za-prihodnost)

## 9. Pilotna izdaja in redno obratovanje

- Prvi pilot vključuje prijavo, prvi uvoz, merilno mesto, Lite in Pro, jasno vrednotenje energije ter obstoječe izvoze. Funkcije iz poznejših odsekov vključujemo po uspešnih preizkusih njihovih podatkov in izračunov.
- Pred prvimi zunanjimi uporabniki preverimo javni HTTPS, pravice med računi, dejanski Moj Elektro uvoz, obdelavo praznih meritev, dostopnost, nalaganje poročila, obnovo iz kopije ter porabo VPS-ja pod sočasno obremenitvijo.
- Vzpostavimo avtomatske teste in gradnjo slik za ciljno arhitekturo, dokumentiran preklop verzije, kopije podatkov izven VPS-ja ter nadzor izpadov, uvozov in prostega prostora. S produkcijskimi podatki delamo po potrjenih pravilih hrambe in dostopa.
- Po pilotu spremljamo, koliko uporabnikov uspešno pride od prijave do prvega grafa, koliko jih shrani cenik in katere odločitve razumejo. Podatke o uporabi zberemo v obsegu, potrebnem za te odločitve.

## Izvedbeni vrstni red

| Val | Naloge in odgovornost | Pogoj za nadaljevanje |
|---|---|---|
| A · lokalni pilot in prvi uvoz | Agent za infrastrukturo pripravi ločen Compose, podatkovni vir in Grafana dashboard. Agent za Rust pripravi ponovljiv vpis in branje sintetičnih intervalov. Agent za uvoz uredi dohitevanje Moj Elektro po izpadu. Vodja izvedbe poveže te dele, doda vodeno izbiro vira, preveri delovanje in zapiše rezultate. | Natančen prenos decimalk in kakovosti. Preverjeni običajni dnevi in oba premika ure. Pilot vidi samo svoj vzorec. Ob izpadu se preskočena obdobja znova obdelajo. |
| B · izbira časovne baze | Rust in infrastruktura izvedeta isti preizkus na MySQL, InfluxDB Core za omejeni pilot in kandidatu za večletno uporabo. Primerjava vključuje sočasne uvoze, korekcije, izvoz, uporabo pomnilnika in obnovo. | Izbrana izdaja, dokumentiran strošek in okolje za večletne poizvedbe. Rezultati pilota s sintetičnimi podatki in meritve pod obremenitvijo so zapisani ločeno. |
| C · podatkovni model in vzporedno branje | Podatkovni agent uredi identiteto mesta, izvor in različice meritev. Rustov agent pripravi dostop do obeh virov in primerjavo izračunov. Agent za infrastrukturo doda operativne metrike in opozorila Grafane. | Pravice se preverijo pred branjem. Analize, finančni izračuni in izvozi se ujemajo s kontrolnimi primeri. Po spremembi meritev se uporabi nov ključ predpomnilnika. |
| D · selitev in povratek | Pripravimo migracijski delavec s ponovljivimi paketi, trajno čakalno vrsto, primerjavo obeh virov in preklopom po računih. | Testna obnova obeh virov. Preverjeni izpad, ponovni zagon, pozni popravek in povratek na MySQL. Produkcijski preklop je samostojen korak na potrjenem okolju. |
| E · dostop in prvi rezultat | Frontend nadaljuje z javno predstavitvijo, vzorčnim prikazom, navodili in prvim grafom. Backend uredi nastavitve mest, status uvozov ter e-poštne in Google tokove. | Telefon, tipkovnica in povečava. Celoten uvoz Moj Elektro je preizkušen z dovoljenim merilnim mestom. Domenski in e-poštni tokovi so preizkušeni na dejanskih nastavitvah. |
| F · finančne odločitve | Ločeno izvedemo shranjevanje različic cenikov, povezavo računov z merilnimi mesti, obračunske postavke in scenarij premika porabe. Frontend prikaže vhodne podatke, izhodišče in razliko. | Finančna kontrola z znanim računom in preverljivimi pravili za izbrano obdobje. Nedosegljiva cena je razvidna v izračunu in poročilu. |
| G · poročila in obvestila | Po stabilizaciji posnetka zabeležimo zgodovino pripravljenih poročil. Dodamo mesečni povzetek, preference ter dostavo s ponovnimi poskusi in preprečevanjem podvajanja. | Ista priprava omogoča prenos vseh razpoložljivih formatov. Prenos je mogoč po ponovnem zagonu. Obvestilo pride v potrjeni testni nabiralnik enkrat. |
| H · naprave in simulacije | Najprej izračunamo primerljive scenarije iz znanih vhodov. Z dovoljenim dostopom dodamo prvo napravo in preverimo njene meritve. Na preverjen model priključimo sezonski, dostopni in 3D-prikaz. | Učinek ukrepa je ponovljiv. Izmerjene vrednosti in predpostavke imajo jasne oznake. | 
| I · pilotna izdaja | Avtomatiziramo teste, gradnjo in obnovo. Preverimo velikost VPS-ja, HTTPS, dostope, stroške in delovanje s prvimi zunanjimi uporabniki. | Obnovljiv testni preklop in potrjeno produkcijsko okolje. |

Naloge z različnimi lastniki datotek tečejo vzporedno. Valova E in F lahko napredujeta na obstoječem MySQL, ko so njuni vhodni podatki potrjeni. Vsak val se zaključi z integracijo, testi in zapisom odprtih pogojev za izdajo. Za nove vire, licence in dostave v zunanji sistem najprej potrdimo dejansko razpoložljivost.

## Stanje lokalnega preverjanja

- **MySQL:** sintetično kopijo smo obnovili po izgubi testne tabele in na novem volumnu. Obe obnovi sta ohranili tudi najmanjšo pozitivno in največjo vrednost v testnem polju `DECIMAL(40,20)`. [Vaja obnove](../../deploy/restore-rehearsal.md)
- **InfluxDB:** ponovitev vzorčnega dne je na svežem volumnu ohranila 287 odčitkov tudi po ponovnem zagonu. Obstoječi pilotni volumen je ob ponovnem vpisu vrnil napako WAL. Neposredno in razdeljeno letno branje sta se na svežem sintetičnem naboru ujemala. Izbira izdaje za večletne poizvedbe ostaja odprta. [Rezultati pilota](../../deploy/influx-pilot/README.md#preverjanje-ponovljivega-vpisa) · [Primerjalni preizkus](influx-comparison-protocol.md)
- **Model meritev:** opredeljeni so zahteve za natančne vrednosti, pozne popravke, preverjanje pravic in dosledne posnetke za branje iz obeh virov. [Pogodba virov](measurement-source-contract.md)
- **Poročila:** prek produkcijske gradnje SvelteKit smo na ločenem MySQL pripravili in prenesli poročilo Lite. Po ponovnem zagonu Rust strežnika in spremembi izvorne meritve je bil ponovni prenos CSV bajtno enak. [Preverjanje analitike](analytics-validation.md#dokončana-razširitev-poročil-litepro)

## Naslednji koraki do prve pilotne izdaje

| Vrstni red | Delo | Merilo zaključka |
|---|---|---|
| 1. Stabilna testna izdaja | Pregledamo lokalne spremembe za obnovo uvoza, shranjevanje poročil in vodeni vnos. Združimo jih v eno testno izdajo in preverimo migracije na kopiji. | Sveža namestitev in nadgradnja obstoječe sheme prestaneta teste prijave, uvoza in izvozov. Pripravljen izvoz ostane na voljo po ponovnem zagonu. |
| 2. Prvi uporabnik | Preizkusimo Moj Elektro z dovoljenim merilnim mestom. Uredimo pot od uvoza do prvega grafa, prikaz vrzeli ter ponastavitev gesla in potrjevanje e-pošte na testni domeni. | Uporabnik sam doda podatke in razume izbrano obdobje, pokritost in naslednje dejanje. Dostop drugega računa do istega mesta je zavrnjen. |
| 3. Prva finančna odločitev | Shranimo cenik z veljavnostjo po obdobjih, povežemo račun z merilnim mestom in uskladimo Finance ter poročila. Na potrjenih cenah preizkusimo premik enega bremena. | Iz kontrolnega računa in meritev dobimo razložljiv rezultat v evrih. Potrjeni cenik, pokritost in predpostavke so vidni ob rezultatu. |
| Vzporedno z 2 in 3. Izbira časovne baze | Ponovimo preizkus na več mestih in triletni zgodovini. Primerjamo točnost, sočasni uvoz, pozne popravke, porabo virov, obnovo in stroške. Preverimo primer napake WAL iz lokalnega pilota. | Izbrana izdaja prestane primerjalni preizkus in ima določeno okolje za testni preklop. [Protokol](influx-comparison-protocol.md) |
| 4. Omejen pilot z uporabniki | Pilot zaženemo na potrjeni domeni prek HTTPS z nadzorom uvozov, preverjeno obnovo in preverjanjem na telefonu. Uporabimo preverjeno podatkovno postavitev. | Prvi uporabniki od prijave pridejo do grafa, finančnega rezultata in poročila. Ekipa zna ob napaki obnoviti storitev in nadaljevati uvoz. |
| 5. Postopen preklop meritev | Po uspešni izbiri časovne baze pripravimo vzporedno branje, prenos zgodovine in dostavo novih uvozov. Najprej preklopimo testna merilna mesta. | Izračuni in izvozi se ujemajo na obeh virih. Preizkušeni so pozni popravki, obnovitev obeh baz in povratek na MySQL. |

Pilot z uporabniki lahko steče na obstoječi postavitvi MySQL in Redis, ko so uporabniške poti preverjene. Napredna obvestila, podatki razsmernikov, simulacije baterije in 3D-prikaz sledijo po preverjanju potrebnih vhodnih podatkov in prvih finančnih izračunov.

Razdelitev dela za [Grafano in dnevni pregled v Lite](grafana-swarm-plan.md) določa lastnike datotek, vzporedna opravila in merila za združitev.
