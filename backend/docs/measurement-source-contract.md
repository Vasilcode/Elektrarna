# Pogodba branja in zapisa meritev

- PostgreSQL preveri pravico do merilnega mesta in vrne seznam potrjenih različic. Ena zahteva, vključno s sestavo poročila, uporablja isti seznam.
- InfluxDB hrani natančno decimalko kot niz, izvorno oznako časa, konec intervala v UTC, register, oznake kakovosti, ID odčitka in različico. Numerični približek je namenjen vizualizaciji. Izračuni uporabljajo `BigDecimal`.
- Branje uporablja mejo `od < konec_intervala <= do`. Lokalni dan v časovnem pasu Europe/Ljubljana ima 92, 96 ali 100 intervalov. SQL med potrjenimi različicami izbere zadnjo za register in konec intervala.
- PostgreSQL zadrži transakcijsko zaklepanje merilnega mesta pri objavi. Po uspešnem sinhronem zapisu vseh paketov InfluxDB transakcija potrdi različico, časovni obseg, revizijo predpomnilnika in stanje uvoza. Če operacija odpove, že dostavljene točke ostanejo zunaj skupine potrjenih različic.
- Poročilo, ki je že pripravljeno in shranjeno, uporablja podatke iz svoje potrjene različice tudi po poznejšem popravku odčitka.

[Postavitev in obnova](storage-migration.md) · [Podatkovne shrambe](../../database/README.md)
