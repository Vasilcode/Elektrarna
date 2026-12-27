#!/usr/bin/env python3
"""Copy a consistent local MySQL snapshot into empty PostgreSQL tables."""
import argparse
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
COMPOSE = ["docker", "compose", "--env-file", "backend/.env", "--env-file", "backend/.env.storage"]
MYSQL = COMPOSE + [
    "exec", "-T", "mysql", "sh", "-c",
    'MYSQL_PWD="$MYSQL_ROOT_PASSWORD" exec mysql -uroot --batch --skip-column-names --raw "$MYSQL_DATABASE"',
]
POSTGRES = COMPOSE + [
    "exec", "-T", "postgres", "psql", "-X", "-v", "ON_ERROR_STOP=1",
    "--single-transaction", "-qAt", "-U", "elektrarna", "-f", "-",
]
TABLES = {
    "users": (),
    "accounts": (),
    "sessions": (),
    "verifications": (),
    "narocniki": ("id",),
    "merilna_mesta": ("id",),
    "uvozi": ("id",),
    "moj_elektro_connections": (),
    "moj_elektro_file_meters": (),
    "electricity_bills": ("id",),
    "prepared_report_bundles": (),
}
BINARY_COLUMNS = {"encrypted_token", "payload"}


def mysql(sql):
    result = subprocess.run(MYSQL, input=sql, text=True, capture_output=True, cwd=ROOT, check=True)
    return result.stdout.splitlines()


def quote_literal(value):
    return "'" + value.replace("'", "''") + "'"


def build_export():
    columns = {table: [] for table in TABLES}
    for line in mysql(
        "SELECT table_name, column_name FROM information_schema.columns "
        "WHERE table_schema=DATABASE() AND extra NOT IN ('STORED GENERATED', 'VIRTUAL GENERATED') ORDER BY ordinal_position;"
    ):
        table, name = line.split("\t")
        if table in columns:
            if not name.isascii() or not name.replace("_", "").isalnum():
                raise ValueError(f"Unexpected column in {table}")
            columns[table].append(name)
    queries = ["SET time_zone='+00:00';", "START TRANSACTION WITH CONSISTENT SNAPSHOT, READ ONLY;"]
    for table, names in columns.items():
        if not names:
            raise ValueError(f"Missing source table {table}")
        pairs = []
        for name in names:
            value = f"`{name}`"
            if name in BINARY_COLUMNS or name == "measurements_revision":
                value = f"HEX({value})"
            pairs.extend([quote_literal(name), value])
        args = ", ".join(pairs)
        queries.append(f"SELECT JSON_ARRAY('{table}', JSON_OBJECT({args})) FROM `{table}`;")
    queries.append("COMMIT;")
    return columns, "\n".join(queries)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target-database", default="elektrarna")
    target = parser.parse_args().target_database
    if not re.fullmatch(r"[a-z][a-z0-9_]{0,62}", target):
        parser.error("Use a local PostgreSQL database name.")
    columns, export_sql = build_export()
    rows = {table: [] for table in TABLES}
    for line in mysql(export_sql):
        table, row = json.loads(line, parse_float=str)
        for column in BINARY_COLUMNS.intersection(row):
            if row[column] is not None:
                row[column] = "\\x" + row[column]
        rows[table].append(row)

    with tempfile.TemporaryFile(mode="w+t", encoding="utf-8") as sql:
        sql.write("SET LOCAL standard_conforming_strings=on; SET LOCAL TIME ZONE 'UTC';\n")
        for table in TABLES:
            sql.write(f"LOCK TABLE {table} IN ACCESS EXCLUSIVE MODE;\n")
            sql.write(f"DO $$ BEGIN IF EXISTS (SELECT 1 FROM {table}) THEN "
                      f"RAISE EXCEPTION '{table} must be empty'; END IF; END $$;\n")
        for table, records in rows.items():
            names = ", ".join(f'"{name}"' for name in columns[table])
            for start in range(0, len(records), 128):
                payload = quote_literal(json.dumps(records[start:start + 128], ensure_ascii=True))
                sql.write(
                    f"INSERT INTO {table} ({names}) SELECT {names} "
                    f"FROM json_populate_recordset(NULL::{table}, {payload}::json);\n"
                )
            sql.write(f"DO $$ BEGIN IF (SELECT count(*) FROM {table}) <> {len(records)} THEN "
                      f"RAISE EXCEPTION 'Count mismatch for {table}'; END IF; END $$;\n")
        for table, keys in TABLES.items():
            for key in keys:
                sql.write(
                    f"DO $$ BEGIN EXECUTE format('ALTER TABLE {table} ALTER COLUMN {key} RESTART WITH %s', "
                    f"COALESCE((SELECT max({key}) + 1 FROM {table}), 1)); END $$;\n"
                )
        sql.seek(0)
        result = subprocess.run(POSTGRES + ["-d", target], stdin=sql, capture_output=True, cwd=ROOT)
        if result.returncode:
            raise RuntimeError("PostgreSQL import failed. The transaction was rolled back.")
    for table, records in rows.items():
        print(f"{table}: {len(records)}")


if __name__ == "__main__":
    try:
        main()
    except (subprocess.CalledProcessError, RuntimeError, ValueError) as error:
        print(f"Migration stopped ({type(error).__name__}).", file=sys.stderr)
        sys.exit(1)
