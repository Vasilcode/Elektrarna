# Pogodba branja meritev iz MySQL in InfluxDB

Ta predlog razširja [računsko pogodbo meritev](measurement-contract.md) za vzporedno branje v valu C. Velja za dnevne prikaze, analize, finance in poročila.

## Vhod in zapis

- Rust v MySQL preveri dostop do notranjega ID-ja merilnega mesta pred branjem ali uporabo Redisa. Uporabniški vmesnik kliče isti API za oba vira. Grafana ima ločen dostop.
- Zahteva določi merilno mesto, časovni obseg, registre in posnetek. Lokalni obseg pretvorimo iz `Europe/Ljubljana` v UTC in uporabimo mejo `od < konec_intervala <= do`. Običajni dan ima 96 pričakovanih intervalov, dneva ob premiku ure pa 92 oziroma 100.
- Oba vira ohranita register, dejanski konec intervala, izvorno časovno oznako, kakovost, izvor, stabilni ID zapisa, točno decimalno vrednost ter identiteto in različico dogodka. Vrednosti iz MySQL `DECIMAL(40,20)` v InfluxDB zapišemo kot decimalni niz, ki ga Rust bere v `BigDecimal`. Približek je namenjen Grafani.
- Surovi prikaz ohrani neznane registre, podvojene vrstice in zapise zunaj pričakovane mreže, kadar jih vsebuje vir. Analitika obdrži obstoječa pravila za te zapise. Prava ničla ostane meritev. Odsoten interval ostane vrzel.

## Popravki in objava

1. Popravek ohrani stabilno identiteto dogodka in dobi višjo različico. InfluxDB shrani različico kot ločeno točko. Ponovna dostava iste različice z isto vsebino ohrani rezultat. Nasprotujoča si vsebina z isto identiteto in različico je napaka, ki se zabeleži za obravnavo.
2. Bralnik izbere najvišjo različico dogodka, vidno v konkretnem posnetku. Različna dogodka za isti register in interval ostaneta ločena, da lahko računsko jedro zazna dvojnik.
3. MySQL v isti transakciji z zapisom meritev spremeni revizijo mesta in zabeleži dogodek za prenos. Delavec v InfluxDB potrdi objavo šele, ko so zapisani vsi pripadajoči dogodki. Obstoječi UUID razlikuje posnetke. Za vrstni red dostave in obnovo potrebujemo ločen trajni položaj v čakalni vrsti.
4. Izračun vse dele zahteve bere iz enega vira in istega posnetka. Ključ Redisa vključuje merilno mesto, vir, revizijo in parametre izračuna. Poročila uporabijo posnetek iz časa priprave. Če InfluxDB nima potrjene ustrezne revizije, zahteva v celoti uporabi MySQL.
5. Adapter vrne stabilen vrstni red po času in stabilnem ID-ju, z obstoječo razvrstitvijo posameznega API-ja. Bere v omejenih časovnih oknih brez preskakovanja ali podvajanja mejnih vrstic. Neuspešen izračun ne objavi delnega odgovora.

## Integracija in preverjanje

- Dostop in podatkovni tok sta v [access.rs](../src/measurement_api/access.rs), [measurements.rs](../src/measurement_api/measurements.rs) in [analytics.rs](../src/measurement_api/analytics.rs). Analitični akumulatorji dobijo iste zapise iz obeh virov.
- Izhodišči za dogodke uvoza sta [Moj Elektro](../src/moj_elektro/store.rs) in [uvoz CSV](../src/moj_elektro/file_import/mod.rs). Revizijo ohranimo pri [ključih predpomnilnika](../src/infrastructure/analytics_cache.rs) in pripravi [poročil](../src/reporting/http/report_bundle_api.rs).
- Pred preklopom primerjamo ključe in izvorne zapise, mejne decimalne vrednosti, pokritost, ničle, oznake, zapise zunaj mreže, enake ponovitve in pozne popravke. Primerjamo tudi analize, centne rezultate in vsebino izvoza. Dostop preverimo z dvema ločenima računoma.
- [Lokalni pilot](../../deploy/influx-pilot/README.md) uporablja sintetično merilno mesto in razdeljene poizvedbe. Večletne poizvedbe, ponovna objava po izpadu in obnovitev obeh virov so pogoji naslednjih faz. MySQL ostane izhodišče za primerjavo in pot za povratek. [Razvojni načrt](elektrarna-si-roadmap.md)
