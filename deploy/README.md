# Objava Elektrarna.si

Produkcijski Compose zažene PostgreSQL, InfluxDB, Redis, Rust, SvelteKit in Caddy. Podatkovni storitvi sta dosegljivi samo na internem Docker omrežju.

Nastavite DNS za izbrano domeno in omogočite vrata TCP 80 in 443 za Caddy. Iz korena projekta ustvarite `.env.production` z dovoljenji 600 po [predlogi](.env.example). Nastavite domeno. PostgreSQL geslo, API ključ in ločeno skrivnost za prijavo ustvarite s tremi ločenimi zagoni `openssl rand -hex 32`. Če uporabljate samodejni uvoz Moj Elektro, nastavite še njegov šifrirni ključ.

Na praznem okolju najprej zaženite shrambe:

```sh
docker compose --env-file .env.production -f compose.prod.yaml up -d postgres influxdb redis
```

Ustvarite operaterski žeton z `docker compose --env-file .env.production -f compose.prod.yaml exec influxdb influxdb3 create token --admin`. Shranite ga kot `INFLUX_TOKEN` v zaščiteno konfiguracijo. S tem žetonom ustvarite bazo `elektrarna_measurements` prek `influxdb3 create database elektrarna_measurements`. Ob nadaljnjih objavah ponovno uporabite obstoječi žeton in podatkovna volumna. [Navodila InfluxDB za zagon in žetone](https://docs.influxdata.com/influxdb3/core/get-started/setup/)

```sh
docker compose --env-file .env.production -f compose.prod.yaml up -d --build --wait --wait-timeout 240
curl -fsS https://IZBRANA_DOMENA/api/health
```

Pred prvo objavo nad obstoječimi podatki obnovite usklajen posnetek PostgreSQL in InfluxDB v testnem okolju ter primerjajte število odčitkov in veljavne različice. Pred naslednjimi posodobitvami shranite dostopen PostgreSQL dump in podprt posnetek volumna InfluxDB iz iste ustavljene točke zapisovanja. Po zagonu preverite prijavo, uvoz, graf in poročilo.
