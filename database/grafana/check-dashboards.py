"""Verify the provisioned Elektrarna Grafana dashboards on synthetic data."""

import argparse
import base64
import json
import math
from datetime import datetime, timedelta, timezone
from pathlib import Path
from urllib.error import HTTPError, URLError
from urllib.request import HTTPRedirectHandler, Request, build_opener
from zoneinfo import ZoneInfo


class NoRedirect(HTTPRedirectHandler):
    def redirect_request(self, *args, **kwargs):
        return None


def require(condition, message):
    if not condition:
        raise ValueError(message)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, default=13000)
    parser.add_argument("--env-file", type=Path, default=Path(__file__).resolve().parents[2] / "backend" / ".env.storage")
    args = parser.parse_args()
    require(1 <= args.port <= 65535, "Invalid local Grafana port.")
    prefix = "GRAFANA_ADMIN_PASSWORD="
    password = next(
        (line.removeprefix(prefix) for line in args.env_file.read_text().splitlines() if line.startswith(prefix)),
        "",
    )
    require(bool(password), "GRAFANA_ADMIN_PASSWORD is missing.")
    auth = "Basic " + base64.b64encode(f"admin:{password}".encode()).decode()
    base = f"http://127.0.0.1:{args.port}"
    opener = build_opener(NoRedirect())

    def request(path, body=None, authenticated=True):
        headers = {"Content-Type": "application/json"}
        if authenticated:
            headers["Authorization"] = auth
        data = None if body is None else json.dumps(body).encode()
        with opener.open(Request(base + path, data=data, headers=headers), timeout=30) as response:
            return json.load(response)

    def dashboard(uid):
        return request(f"/api/dashboards/uid/{uid}")["dashboard"]

    def query(board, start, end):
        queries = [
            dict(target, refId=f"{panel['id']}{target['refId']}", intervalMs=900000, maxDataPoints=100)
            for panel in board["panels"]
            for target in panel.get("targets", [])
        ]
        result = request("/api/ds/query", {
            "queries": queries,
            "from": str(int(start.timestamp() * 1000)),
            "to": str(int(end.timestamp() * 1000)),
        })["results"]
        data = {}
        for target in queries:
            ref = target["refId"]
            response = result.get(ref, {})
            require(not response.get("error"), f"{board['uid']} panel {ref}: SQL query failed.")
            frames = response.get("frames", [])
            require(bool(frames), f"{board['uid']} panel {ref}: missing frame.")
            data[ref] = frames[0]["data"]["values"]
        return data

    try:
        request("/api/dashboards/uid/elektrarna-pilot-meter", authenticated=False)
    except HTTPError as error:
        require(error.code in (401, 403), "Unexpected response for anonymous access.")
    else:
        raise ValueError("Anonymous dashboard access is enabled.")

    daily = dashboard("elektrarna-pilot-meter")
    history = dashboard("elektrarna-pilot-meter-history")
    finance = dashboard("elektrarna-pilot-finance")
    operations = dashboard("elektrarna-pilot-import-operations")
    require(daily.get("graphTooltip") == 1, "The daily shared crosshair is disabled.")
    for board in (daily, history, finance):
        expected = {
            f"/d/{other['uid']}": board is not finance and other is not finance
            for other in (daily, history, finance) if other is not board
        }
        links = board.get("links", [])
        require(len(links) == len(expected) and {
            link["url"]: link.get("keepTime", False) for link in links
        } == expected, f"{board['uid']}: incorrect dashboard destinations or time behavior.")

    for day, expected in (("2026-03-29", 92), ("2026-06-18", 96), ("2026-06-19", 96), ("2026-10-25", 100)):
        start = datetime.fromisoformat(day).replace(tzinfo=ZoneInfo("Europe/Ljubljana"))
        end = start + timedelta(days=1)
        result = query(daily, start, end)
        comparison = query(history, start, end)
        require(len(result["9A"][0]) == expected, f"{day}: wrong number of daily intervals.")
        require(all(len(cols[0]) == expected for cols in comparison.values()), f"{day}: wrong number of comparison intervals.")
        if day == "2026-06-18":
            require(math.isclose(result["7A"][0][0], 1.372), "Unexpected peak value.")
            require(result["7A"][1] == [1781808300000], "Unexpected peak time.")
            require(result["1A"][0] == result["4A"][0] == result["3A"][0], "Daily time axes disagree.")
            require(set(result["1A"][0]).issubset(result["2A"][0]), "Power has a different time axis.")
            require(result["1A"][1][40] is None and result["4A"][1][0] == 0, "A gap and a true zero must remain distinct.")
            require(sum(value is not None for value in comparison["2A"][2]) == 96, "Missing baseline for June 11.")
        if day == "2026-06-19":
            require(result["5A"][0] == [None] and result["7A"][0] == [None] and result["8A"][0] == [0], "Unexpected result for an empty day.")
        if day == "2026-10-25":
            require(sum(value is not None for value in comparison["2A"][2]) == 92, "Ambiguous autumn intervals must not be matched.")
        print(f"PASS {day}: {expected} intervals, daily and comparison")

    values = query(finance, datetime(2026, 6, 1, tzinfo=timezone.utc), datetime(2026, 9, 1, tzinfo=timezone.utc))
    require(values["3A"][1:] == [[23, 0, None], [3.2, 0, None], [-19.8, 0, None], [
        "Cenik potrjen", "Cenik potrjen", "Manjkajo meritve",
    ]], "Unexpected populated, zero or absent finance values.")
    start = datetime(2026, 6, 18, tzinfo=timezone.utc)
    values = query(operations, start, start + timedelta(days=1))
    require(len(values["7A"][0]) == 6 and values["5A"][0] == [2100] and values["6A"][0] == ["Napaka"],
            "Unexpected import states, count or age.")
    print("PASS anonymous access denied, finance values and import operations")


if __name__ == "__main__":
    try:
        main()
    except (OSError, URLError, ValueError, KeyError, IndexError, TypeError) as error:
        raise SystemExit(f"Dashboard verification failed: {error}") from None
