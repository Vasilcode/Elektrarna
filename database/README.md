# Podatkovne shrambe Elektrarne

Lokalne storitve tečejo v projektu `besolar-dev`. Iz korena repozitorija zaženite `./dev up`. Ukaz `./dev storage` pripravi shrambe brez ponovne gradnje aplikacije.

| Mapa | Vsebina |
| --- | --- |
| [postgres](postgres/migrations) | Relacijske migracije, uporabniki, pravice, uvozi, računi in različice meritev |
| [influxdb](influxdb/README.md) | Shema časovnih vrst in vzorčni operativni dogodki |
| [grafana](grafana/README.md) | Nadzorne plošče za lokalne sintetične podatke, podatkovni vir in preizkus |

Rust uporabi SQLx za migracije PostgreSQL. Dejanski odčitki so v InfluxDB. Redis omogoča predpomnjenje analitike. [Objava in obnova](../deploy/README.md)
