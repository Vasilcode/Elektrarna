# Lokalni pilot InfluxDB in Grafane

Pilot prikazuje 15-minutne meritve sintetičnega merilnega mesta `pilot-1`. Potrebuje Docker Compose, `openssl`, `jq` in Rust. InfluxDB je dosegljiv na `127.0.0.1:18181`, Grafana pa na `127.0.0.1:13000`. Podatke hranita trajna volumna v projektu `besolar-dev`.

InfluxDB 3 Core zahteva za povezavo z Grafano skrbniški žeton. Grafana za ta lokalni preizkus dobi svoj žeton z dostopom do sintetične instance. Za produkcijsko povezavo potrebujemo žeton samo za branje ustrezne baze. [Uporaba Grafane z InfluxDB 3 Core](https://docs.influxdata.com/influxdb3/core/visualize-data/grafana/) · [Dovoljenja žetonov](https://docs.influxdata.com/influxdb3/explorer/manage-tokens/)

## Lokalni zagon

Iz korena repozitorija zaženite `./dev storage`. Isti korak izvede `./dev up`. PostgreSQL, InfluxDB in Grafana tečejo v projektu `besolar-dev`. Geslo Grafane in lokalni žetoni so v `backend/.env.storage`. Na starih volumnih je ostal prejšnji testni nabor za diagnostiko.

## Vnos in pregled meritev

Iz korena repozitorija zaženite spodnja ukaza za vnos in preverjanje meritev. Za hiter pregled zadošča sintetični dan 18. junij 2026. Če izpustite možnosti `--from` in `--to`, Rust obdela celotno leto 2026.

```sh
(
  set -e
  cd backend
  export INFLUX_PILOT_TOKEN="$(sed -n 's/^INFLUX_PILOT_TOKEN=//p' .env.storage)"
  cargo run --locked --example influx_pilot -- seed --from 2026-06-18 --to 2026-06-18
  cargo run --locked --example influx_pilot -- verify --from 2026-06-18 --to 2026-06-18
  cargo run --locked --example influx_pilot -- verify-native --from 2026-06-18 --to 2026-06-18
)
```

`verify` izpiše število poizvedb in ponovitev z ožjim časovnim oknom. `verify-native` zahteva celotno obdobje v eni poizvedbi. Primerjava obeh načinov pokaže, kdaj InfluxDB Core doseže omejitev števila datotek.

Odprite [Pilot meritev elektrike](http://127.0.0.1:13000/d/elektrarna-pilot-meter/pilot-meritev-elektrike) in se prijavite kot `admin` z geslom `GRAFANA_ADMIN_PASSWORD` iz lokalne datoteke `backend/.env.storage`.

- **Prevzem in oddaja** prikazuje par stolpcev za 15-minutno energijo v kWh. Ponoči ima oddaja uporabno meritev 0 kWh. Prevzem med 10.00 in 10.15 manjka.
- **Povprečna moč** prikazuje četrturne vrednosti v kW. Povzetek nad grafom pokaže najvišjo povprečno moč in lokalni začetek intervala. Neveljavni interval od 18.15 do 18.30 je prazen.
- **Pokritost in kakovost** prikazuje uporabne, označene, neveljavne in manjkajoče intervale. Pri oddaji med 12.00 in 12.15 je oznaka kakovosti, vrednost pa ostane vidna tudi v grafu energije.
- **Odčitki po 15-minutnih intervalih** omogočajo pregled točnih decimalnih vrednosti v tabeli. Dnevni grafi imajo skupni kazalec na začetku prikazanega intervala.

Pregled podpira časovni razpon do 25 ur in ure prikazuje v časovnem pasu Europe/Ljubljana. Tabela `meter_intervals` hrani konec intervala v UTC, decimalno vrednost kot besedilo in približek za graf. Poizvedbe za posamezen dan vključijo meritve po začetku dneva do vključno konca dneva. Natančno ujemanje izračunov preverja Rust.

Za ponovni zagon uporabite `./dev storage`. Ukaz `./dev stop` ustavi lokalne storitve in ohrani podatke.

## Primerjava in vzorčni mesečni stroški

- [Primerjava s prejšnjim tednom](http://127.0.0.1:13000/d/elektrarna-pilot-meter-history) primerja iste lokalne četrt ure na izbranem dnevu in sedem dni prej. Za privzeti pogled poleg 18. junija naložite še 11. junij 2026 z ukazom `seed --from 2026-06-11 --to 2026-06-11`. Dvoumni ponovljeni intervali nimajo primerjalne vrednosti.
- [Vzorčni mesečni stroški](http://127.0.0.1:13000/d/elektrarna-pilot-finance) prikazujejo sintetične rezultate finančnega jedra Rust. Junija je strošek prevzema 23,00 €, vrednost oddaje 3,20 € in razlika −19,80 €. Julija je rezultat 0 €, avgusta pa znesek manjka zaradi nepopolnih meritev.

Finančni vzorec naložite iz korena repozitorija:

```sh
(
  set -e
  influx_token="$(sed -n 's/^INFLUX_PILOT_TOKEN=//p' backend/.env.storage)"
  test -n "$influx_token"
  payload="$(cd backend && cargo run --quiet --locked --example grafana_finance_fixture)"
  test -n "$payload"
  printf '%s\n' "$payload" | curl --fail --silent --show-error \
      --header "Authorization: Bearer $influx_token" \
      --data-binary @- \
      'http://127.0.0.1:18181/api/v3/write_lp?db=elektrarna_pilot&precision=nanosecond'
)
```

## Preverjanje ponovljivega vpisa

Na svežem lokalnem pilotnem volumnu s sliko `influxdb:3.12.4-core` se je pri treh zaporednih vpisih vzorčnega dne 18. junija ohranilo vseh 287 odčitkov. Ločen preizkus je po ponovnem zagonu InfluxDB vrnil enake odčitke tudi po ponovnem vpisu. Rezultat je v obeh primerih 95 od 96 skupnih intervalov in natančni neto prevzem 10,533000000000000095 kWh.

Na prvotnem pilotnem volumnu je bilo branje uspešno. Pri prvem vpisu po ponovnem zagonu je InfluxDB vrnil HTTP 500 in prijavil, da datoteka WAL že obstaja. Volumen je ohranjen za diagnostiko. Temu primeru je treba slediti pred izbiro postavitve za daljša obdobja. [Razvojni načrt](../../backend/docs/elektrarna-si-roadmap.md#1-pilot-influxdb-in-izbira-izdaje)

Na ločeni kopiji prvotnega volumna se je napaka ponovila. InfluxDB je preskočil poškodovane segmente WAL 17–27, nato poskusil zapisati v že obstoječi segment 17. Po umiku poškodovanih segmentov na kopiji sta branje in pisanje spet delovala, vendar je kopija vrnila samo 64.000 od pričakovanih 105.119 vrstic. Za celoten sintetični nabor uporabite svež volumen in ponovite `seed` ter `verify`. Prvotni volumen je primeren za nadaljnjo diagnostiko.

## Sintetični dogodki uvoza

Po zagonu izoliranega pilota lahko v isto pilotsko bazo naložite še [vzorec uvozov](fixtures/import-operations.lp). Iz mape `deploy/influx-pilot` zaženite:

```sh
(
  set -e
  influx_token="$(sed -n 's/^INFLUX_PILOT_TOKEN=//p' backend/.env.storage)"
  test -n "$influx_token"
  curl --fail --silent --show-error \
    --header "Authorization: Bearer $influx_token" \
    --data-binary @deploy/influx-pilot/fixtures/import-operations.lp \
    'http://127.0.0.1:18181/api/v3/write_lp?db=elektrarna_pilot&precision=nanosecond'
)
```

Odprite [Stanje uvozov](http://127.0.0.1:13000/d/elektrarna-pilot-import-operations). Vzorec vsebuje šest dogodkov za `pilot-1` z dne 18. junija 2026. Zadnji poskus je ob 22.35 UTC in je neuspešen. Zadnji uvoz z odčitki je ob 22.05 UTC, zadnji odčitek pa ob 22.00 UTC. Čas poskusa je od zadnjega odčitka oddaljen 35 minut.

## Preverjanje vseh dashboardov

V izolirano pilotsko bazo naložite finančni vzorec in dogodke uvoza po navodilih zgoraj. Za merilne primere naložite dneve 22. in 29. marca, 11. in 18. junija ter 18. in 25. oktobra 2026. Dan 19. junija pustite brez odčitkov. Pri vsakem dnevu zaženite `seed` z istim datumom v `--from` in `--to`.

Iz korena projekta zaženite:

```sh
python3 deploy/influx-pilot/check-dashboards.py
```

Preizkus bere skrbniško geslo iz lokalnega `backend/.env.storage` in pošilja zahteve na `127.0.0.1`. Preveri zavrnitev anonimnega dostopa, časovne meje in ujemanje prikazov, prazne meritve, finančne vrednosti ter operativne dogodke. Za ločen testni zagon lahko podate `--port` in `--env-file`.
