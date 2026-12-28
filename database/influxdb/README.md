# InfluxDB

Baza `elektrarna_measurements` uporablja tabelo `measurement_intervals`. Oznake `meter_id`, `register` in `revision` ter UTC konec intervala določajo točko. Polja `reading_id`, `source_time`, `value_decimal`, `quality_json` ter zgodovinsko `imported_at` ohranijo izvorni zapis. Rust za izračune prebere točno decimalko iz `value_decimal`. Polje `value_approx` je namenjeno vizualizaciji.

`elektrarna_pilot` vsebuje sintetične vzorce za [Grafano](../grafana/README.md). Datoteke InfluxDB so v trajnem volumnu `besolar-dev_influx_data`. [Različice in objava meritev](../../backend/docs/storage-migration.md)
