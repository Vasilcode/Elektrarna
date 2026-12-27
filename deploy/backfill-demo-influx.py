#!/usr/bin/env python3
"""Backfill unowned local demo meter readings and verify the exact InfluxDB rows."""
import argparse
import datetime as dt
import itertools
import json
from pathlib import Path
import subprocess
import urllib.parse
import urllib.request

ROOT = Path(__file__).resolve().parents[1]
ORIGIN = "http://127.0.0.1:18181"
DATABASE = "elektrarna_measurements"
TABLE = "measurement_intervals"
SOURCE_SQL = """
SET time_zone='+00:00';
SELECT JSON_ARRAY(CAST(r.id AS CHAR), CAST(r.merilno_mesto_id AS CHAR),
    r.reading_type, DATE_FORMAT(r.cas_utc, '%Y-%m-%dT%H:%i:%sZ'),
    r.cas_izvorni, CAST(r.vrednost AS CHAR),
    CAST(r.reading_qualities AS CHAR),
    DATE_FORMAT(r.uvozeno, '%Y-%m-%dT%H:%i:%sZ'))
FROM meritve r
JOIN merilna_mesta m ON m.id=r.merilno_mesto_id
WHERE m.owner_user_id IS NULL
"""


def escaped(text, chars):
    return "".join("\\" + char if char in chars else char for char in text)


def as_field(text):
    if any(char in text for char in "\r\n"):
        raise ValueError("Unexpected newline in measurement metadata")
    return '"' + escaped(text, '\\"') + '"'


def line(reading):
    reading_id, meter, register, stamp, original, value, quality, imported = reading
    epoch = int(dt.datetime.fromisoformat(stamp).timestamp())
    tags = f"meter_id={meter},register={escaped(register, ' ,=')},revision=1"
    fields = {
        "reading_id": reading_id, "source_time": original, "value_decimal": value,
        "quality_json": quality if quality is not None else "null", "imported_at": imported or "",
    }
    encoded = ",".join(f"{key}={as_field(item)}" for key, item in fields.items())
    return f"{TABLE},{tags} {encoded},value_approx={float(value)} {epoch}"


def request(path, token, body, content_type):
    req = urllib.request.Request(
        ORIGIN + path, data=body, headers={
            "Authorization": f"Bearer {token}", "Content-Type": content_type,
        },
    )
    with urllib.request.urlopen(req, timeout=60) as response:
        return response.read()


def utc_timestamp(value):
    stamp = dt.datetime.fromisoformat(value)
    return stamp.replace(tzinfo=dt.timezone.utc) if stamp.tzinfo is None else stamp.astimezone(dt.timezone.utc)


def verify(day, readings, token):
    start = dt.date.fromisoformat(day)
    end = start + dt.timedelta(days=1)
    query = {
        "db": DATABASE,
        "q": f"SELECT * FROM {TABLE} WHERE time >= '{start}T00:00:00Z' AND time < '{end}T00:00:00Z'",
        "format": "json",
    }
    actual = json.loads(request("/api/v3/query_sql", token, json.dumps(query).encode(), "application/json"))
    expected_rows = {
        row[0]: (row[1], row[2], utc_timestamp(row[3]), row[4], row[5], row[6] or "null", row[7] or "")
        for row in readings
    }
    actual_rows = {
        row["reading_id"]: (
            row["meter_id"], row["register"], utc_timestamp(row["time"]),
            row["source_time"], row["value_decimal"], row["quality_json"], row["imported_at"],
        )
        for row in actual
    }
    if len(actual) != len(readings) or actual_rows != expected_rows or any(row["revision"] != "1" for row in actual):
        raise ValueError(f"InfluxDB comparison failed for {day}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--date", type=dt.date.fromisoformat, help="Verify and replay one UTC day")
    args = parser.parse_args()
    source_sql = SOURCE_SQL
    if args.date:
        end = args.date + dt.timedelta(days=1)
        source_sql += f" AND r.cas_utc >= '{args.date}' AND r.cas_utc < '{end}'"
    source_sql += " ORDER BY r.cas_utc, r.id;\n"
    env_file = ROOT / "backend" / ".env.storage"
    token = next(line.split("=", 1)[1] for line in env_file.read_text().splitlines()
                 if line.startswith("INFLUX_PILOT_TOKEN="))
    command = [
        "docker", "compose", "--env-file", "backend/.env", "exec", "-T", "mysql", "sh", "-c",
        'MYSQL_PWD="$MYSQL_ROOT_PASSWORD" exec mysql -uroot --quick --batch --skip-column-names --raw "$MYSQL_DATABASE"',
    ]
    write_path = "/api/v3/write_lp?" + urllib.parse.urlencode({
        "db": DATABASE, "precision": "second", "accept_partial": "false", "no_sync": "false",
    })
    count = 0
    with subprocess.Popen(command, cwd=ROOT, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as source:
        source.stdin.write(source_sql)
        source.stdin.close()
        rows = (json.loads(row) for row in source.stdout)
        for _, week in itertools.groupby(rows, key=lambda row: dt.date.fromisoformat(row[3][:10]).toordinal() // 7):
            batch = list(week)
            request(write_path, token, "\n".join(map(line, batch)).encode(), "text/plain")
            for day, daily_rows in itertools.groupby(batch, key=lambda row: row[3][:10]):
                daily = list(daily_rows)
                verify(day, daily, token)
                count += len(daily)
                if day.endswith("-01"):
                    print(f"{day}: {count} verified readings", flush=True)
        if source.wait() or not count:
            raise RuntimeError("The MySQL export did not finish successfully")
    print(f"Verified {count} demo readings.")


if __name__ == "__main__":
    main()
