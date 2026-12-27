# Lokalna vaja obnove MySQL

Vaja uporabi storitev MySQL iz produkcijske konfiguracije Compose v novem lokalnem projektu. V sintetično tabelo zapiše tri decimalne vrednosti, jih izvozi in preveri obnovo po izgubi tabele in po izgubi testnega podatkovnega volumna.

Iz korena repozitorija na razvojnem računalniku zaženi:

```sh
set -eu
umask 077
rehearsal_config="$(git rev-parse --show-toplevel)/compose.prod.yaml"
rehearsal_dir="$(mktemp -d)"
rehearsal_project="elektrarna-rehearsal-$(openssl rand -hex 6)"
rehearsal_env="$rehearsal_dir/compose.env"
rehearsal_backup="$rehearsal_dir/backup.sql"

cat > "$rehearsal_env" <<'ENV'
APP_DOMAIN=restore-rehearsal.invalid
MYSQL_PASSWORD=local-rehearsal-password
MYSQL_ROOT_PASSWORD=local-rehearsal-root-password
API_HMAC_KEY=unused-by-mysql
AUTH_SECRET=unused-by-mysql
ENV

rehearsal_compose() {
  docker compose -p "$rehearsal_project" --env-file "$rehearsal_env" -f "$rehearsal_config" "$@"
}
rehearsal_sql() {
  rehearsal_compose exec -T mysql sh -c 'MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -u root --batch --skip-column-names "$MYSQL_DATABASE"'
}
rehearsal_cleanup() {
  rehearsal_compose down --volumes
  rm -f "$rehearsal_dir/compose.env" "$rehearsal_dir/backup.sql" \
    "$rehearsal_dir/expected.tsv" "$rehearsal_dir/restored.tsv"
  rmdir "$rehearsal_dir"
}

test -z "$(rehearsal_compose ps --all -q)"
test -z "$(docker volume ls -q --filter "label=com.docker.compose.project=$rehearsal_project")"
trap rehearsal_cleanup EXIT
rehearsal_compose up -d --wait --wait-timeout 120 mysql

rehearsal_sql <<'SQL'
CREATE TABLE restore_rehearsal_marker (
  id INT PRIMARY KEY,
  kwh DECIMAL(40,20) NOT NULL
);
INSERT INTO restore_rehearsal_marker VALUES
  (1, 0), (2, 0.00000000000000000001), (3, 99999999999999999999.99999999999999999999);
SQL

rehearsal_read() {
  printf '%s\n' 'SELECT id, kwh FROM restore_rehearsal_marker ORDER BY id;' | rehearsal_sql
}
rehearsal_read > "$rehearsal_dir/expected.tsv"
test "$(wc -l < "$rehearsal_dir/expected.tsv")" -eq 3
rehearsal_compose exec -T mysql sh -c '
  MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysqldump -u root --single-transaction \
    --no-tablespaces --set-gtid-purged=OFF --routines --triggers --hex-blob \
    --databases "$MYSQL_DATABASE"
' > "$rehearsal_backup"
test -s "$rehearsal_backup"

printf '%s\n' 'DROP TABLE restore_rehearsal_marker;' | rehearsal_sql
rehearsal_sql < "$rehearsal_backup"
rehearsal_read > "$rehearsal_dir/restored.tsv"
diff -u "$rehearsal_dir/expected.tsv" "$rehearsal_dir/restored.tsv"
printf '%s\n' 'Obnova po izgubi tabele je uspela.'

rehearsal_compose down --volumes
rehearsal_compose up -d --wait --wait-timeout 120 mysql
rehearsal_sql < "$rehearsal_backup"
rehearsal_read > "$rehearsal_dir/restored.tsv"
diff -u "$rehearsal_dir/expected.tsv" "$rehearsal_dir/restored.tsv"
printf '%s\n' 'Obnova na novem volumnu je uspela.'
```

Oba koraka morata vrniti iste tri vrstice z vsemi decimalnimi mesti. Vaja ob izhodu odstrani svoj projekt, volumen in začasne datoteke.

Pred produkcijsko selitvijo posebej preverimo obnovo celotne sheme in reprezentativnega nabora, usklajeno obnovo obeh podatkovnih virov ter nadaljevanje uvoza z iste potrjene revizije. Varnostno kopijo hranimo zunaj VPS-ja. Zabeležimo največjo sprejemljivo izgubo podatkov, čas obnove ter izid preklopa nazaj na MySQL. [Razvojni načrt](../backend/docs/elektrarna-si-roadmap.md) · [Produkcijska postavitev](README.md)
