# Primerjalni preizkus časovnih baz

Primerjamo MySQL 8.4 iz obstoječega preizkusa z InfluxDB 3 Core v lokalnem pilotu in kandidatom za večletno uporabo iz [razvojnega načrta](elektrarna-si-roadmap.md#1-pilot-influxdb-in-izbira-izdaje). Vsak kandidat dobi isti vhod in enake scenarije. Shranimo različico slike, konfiguracijo, nastavitve hrambe, omejitve virov in stanje kompakcije.

## Podatki in okna

1. **Osnovni vzorec.** Generator za eno sintetično mesto v letu 2026 pripravi 105.119 odčitkov. Vzorec vključuje vrzel, pravo ničlo, negativni odčitek, oznako kakovosti ter oba premika ure.
2. **Primerljiva obremenitev.** Razširjeni generator naj pripravi isti nabor kot preizkus MySQL: 99 mest z letom podatkov in eno s tremi leti, skupaj 10.722.528 osnovnih vrstic pred vnosom vrzeli in popravkov. MySQL uporabi dejansko shemo `meritve` z indeksom po mestu in času ter `DECIMAL(40,20)`. Osnovni pilot uporablja manjšo testno tabelo.
3. **Kontrolna okna.** Običajni dan (96 intervalov), pomladni (92) in jesenski premik (100), prestopni februar (2.784), celo leto 2026 (35.040) in obdobje od 1. 1. 2024 do 31. 12. 2026 (105.216). Števci so na register pred vrzelmi. Vsa okna uporabijo lokalne meje v `Europe/Ljubljana` in izraz `od < konec_intervala <= do`.
4. **Točnost.** Kontrolna zapisa sta `0.00000000000000000001` in `99999999999999999999.99999999999999999999`. Generator shrani pričakovane števce, oznake kakovosti, izvorne časovne oznake, identitete ter pričakovani rezultat po vsakem popravku. [Pogodba meritev](measurement-contract.md) · [Primerjalni nabor MySQL](mysql-redis-benchmark.md)

## Ponovitev lokalnega pilota

Pripravi svežo izolirano instanco in okolje iz [navodil pilota](../../deploy/influx-pilot/README.md). Iz mape `backend` zaženi:

```sh
cargo run --locked --example influx_pilot -- seed
cargo run --locked --example influx_pilot -- verify
cargo run --locked --example influx_pilot -- verify-native --from 2026-06-18 --to 2026-06-18
cargo run --locked --example influx_pilot -- verify-native
```

`verify` sestavi rezultat iz krajših poizvedb in izpiše njihovo število. `verify-native` poskusi prebrati celotni razpon z eno poizvedbo. Če ta zahteva doseže omejitev števila datotek, zabeleži odgovor in ga obravnavaj kot omejitev te konfiguracije.

Na svežem lokalnem volumnu InfluxDB 3 Core 3.12.4 sta oba načina vrnila vseh 105.119 vrstic z enakimi seštevki in pokritostjo. V enem zagonu je razdeljeno letno branje trajalo 2,52 s v 183 poizvedbah. Neposredna letna poizvedba je trajala 8,32 s. Meritev zajema tudi prenos in razčlenjevanje odgovora. Za primerjavo izdaj potrebujemo ponovitve in večji nabor.

## Čas, ujemanje in obnova

1. Na istem gostitelju baze preizkusi zaporedno z enakimi omejitvami procesorja in pomnilnika. Za vsako okno izmeri pet prvih branj po nadzorovanem ponovnem zagonu in 100 ogretih ponovitev. Ločeno zapiši neposredno poizvedbo, sestavljeno branje in celoten čas Rust API-ja. Zabeleži p50/p95, število zahtev in vrstic, najvišjo porabo pomnilnika, porabo procesorja ter prostora.
2. Ponovi meritev pri sočasnem uvozu popravkov, petih različnih analizah, poizvedbi Grafane in pripravi poročila. Najprej meri brez predpomnilnika, nato z ločeno serijo zadetkov v Redisu. Uporabi enak razpored zahtev za vse kandidate.
3. Primerjaj točne decimalke, kakovost, izvor, stabilno identiteto in izbrano različico vsake vrstice. Nad istimi zapisi primerjaj pokritost, odjem, oddajo, neto energijo, konice, sezonske rezultate, centne izračune in strukturirano vsebino poročil. Za približne vrednosti Grafane uporabi ločeno toleranco.
4. Najprej ponovi identičen vpis. Nato napiši popravek, dostavi starejšo različico, prekini uvoz, ponovno zaženi storitev ter ponovi prenos. Viri morajo vrniti isti veljavni posnetek. Obnovi še iz kopije na drugem testnem volumnu in ponovi primerjavo po objavi. [Različice in posnetki](measurement-source-contract.md)
5. Pred izbiro izdaje zabeleži odstopanja, stroške, podprto hrambo in obnovo ter izmerjeno zmogljivost pri pričakovani obremenitvi.
