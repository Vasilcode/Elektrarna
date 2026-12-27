use std::{
    env,
    error::Error,
    fmt::Write,
    process::ExitCode,
    str::FromStr,
    time::{Duration, Instant},
};

use backend::{
    energy::{CalculationWindow, SeriesCalculator, SeriesKind, energy_balance},
    periods::{Period, date_range},
    quality::QualityRollup,
};
use bigdecimal::BigDecimal;
use chrono::{DateTime, Datelike, NaiveDateTime, SecondsFormat, TimeDelta, Timelike};
use chrono_tz::Europe::Ljubljana;
use reqwest::{Client, Url, redirect::Policy};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{MySql, MySqlPool, QueryBuilder, mysql::MySqlPoolOptions};

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

const DATABASE: &str = "elektrarna_pilot";
const METER: &str = "pilot-1";
const INTERVAL_SECONDS: u32 = 900;
const DEFAULT_FROM: &str = "2026-01-01";
const DEFAULT_TO: &str = "2026-12-31";
const SAMPLE_DAY: &str = "2026-06-18";
const MAX_QUERY_DURATION: TimeDelta = TimeDelta::hours(48);
const SERIES: [(&str, SeriesKind); 3] = [
    ("export", SeriesKind::Energy),
    ("import", SeriesKind::Energy),
    ("power", SeriesKind::AveragePower),
];

const HELP: &str = "Usage: cargo run --locked --example influx_pilot -- <seed|verify|verify-native> [--from YYYY-MM-DD] [--to YYYY-MM-DD]

Both dates are inclusive calendar days in Europe/Ljubljana. Defaults: 2026-01-01 through 2026-12-31.
seed writes the deterministic synthetic fixture to elektrarna_pilot.
verify reads the selected window and compares records and exact energy calculations.
verify-native performs the same comparison with one InfluxDB SQL query.

INFLUX_PILOT_TOKEN      InfluxDB 3 token for the local pilot (required).
INFLUX_PILOT_URL        Default http://127.0.0.1:18181. Loopback hosts only.
PILOT_MYSQL_URL        Optional isolated local MySQL database URL ending in /elektrarna_pilot.
                       seed also writes the fixture there, and verify checks both databases.
";

enum Command {
    Seed,
    Verify,
    VerifyNative,
}

fn arguments() -> Result<Option<(Command, Period)>> {
    let mut args = env::args().skip(1);
    let command = match args.next().as_deref() {
        None | Some("--help" | "-h") => return Ok(None),
        Some("seed") => Command::Seed,
        Some("verify") => Command::Verify,
        Some("verify-native") => Command::VerifyNative,
        Some(other) => return Err(format!("Unknown command {other}. See --help.").into()),
    };
    let (mut from, mut to) = (None, None);
    while let Some(argument) = args.next() {
        let target = match argument.as_str() {
            "--help" | "-h" => return Ok(None),
            "--from" => &mut from,
            "--to" => &mut to,
            _ => return Err(format!("Unknown option {argument}. See --help.").into()),
        };
        if target.is_some() {
            return Err(format!("Repeated option {argument}.").into());
        }
        *target = Some(
            args.next()
                .ok_or_else(|| format!("{argument} requires a date."))?,
        );
    }

    let selected = period(
        from.as_deref().unwrap_or(DEFAULT_FROM),
        to.as_deref().unwrap_or(DEFAULT_TO),
    )?;
    let year = period(DEFAULT_FROM, DEFAULT_TO)?;
    if selected.start < year.start || selected.end > year.end {
        return Err("The synthetic fixture covers only the 2026 calendar year.".into());
    }
    Ok(Some((command, selected)))
}

fn period(from: &str, to: &str) -> Result<Period> {
    date_range(from, to)
        .map_err(|error| format!("Invalid date range {from} through {to}: {error:?}").into())
}

#[derive(Debug, PartialEq, Eq, sqlx::FromRow)]
struct Reading {
    interval_end: i64,
    series: String,
    value_decimal: BigDecimal,
    quality_json: String,
    quality_state: String,
    source_time: String,
}

fn fixture(window: &Period) -> Vec<Reading> {
    let step = i64::from(INTERVAL_SECONDS);
    let mut readings = Vec::new();
    for interval_end in ((window.start.timestamp() + step)..=window.end.timestamp())
        .step_by(INTERVAL_SECONDS as usize)
    {
        let utc_end = DateTime::from_timestamp(interval_end, 0).unwrap();
        let local_start = (utc_end - TimeDelta::seconds(step)).with_timezone(&Ljubljana);
        let hour = local_start.hour();
        let quarter = local_start.minute() / 15;
        let sample_day = (local_start.month(), local_start.day()) == (6, 18);
        let import_milli = 110
            + if (17..21).contains(&hour) { 165 } else { 0 }
            + i64::from((local_start.ordinal() + 7 * hour + 13 * quarter) % 70);
        let day_length = if (4..=9).contains(&local_start.month()) {
            7
        } else {
            5
        };
        let daylight = (day_length - (i64::from(hour) - 13).abs()).max(0);
        let export_milli = daylight * (24 + i64::from(local_start.ordinal() % 9));
        let import = BigDecimal::new((import_milli * 1_000_000_000_000_000 + 1).into(), 18);
        let export = BigDecimal::new((export_milli * 1_000_000_000_000_000).into(), 18);
        let power = &import * BigDecimal::from(4);
        let source_time = utc_end.to_rfc3339_opts(SecondsFormat::Secs, true);

        for ((series, _), mut value_decimal) in SERIES.into_iter().zip([export, import, power]) {
            if sample_day && (hour, quarter, series) == (10, 0, "import") {
                continue;
            }
            let (quality_state, quality_json) = match (sample_day, hour, quarter, series) {
                (true, 12, 0, "export") => ("annotated", r#"["pilot-quality"]"#),
                (true, 18, 1, "power") => {
                    value_decimal = -value_decimal;
                    ("invalid", r#"["pilot-invalid"]"#)
                }
                _ => ("usable", "[]"),
            };
            readings.push(Reading {
                interval_end,
                series: series.into(),
                value_decimal,
                quality_json: quality_json.into(),
                quality_state: quality_state.into(),
                source_time: source_time.clone(),
            });
        }
    }
    readings
}

fn line_protocol(readings: &[Reading]) -> String {
    let mut body = String::new();
    for reading in readings {
        let exact = reading.value_decimal.normalized().to_plain_string();
        let approximate: f64 = exact.parse().expect("bounded synthetic reading");
        let quality = reading
            .quality_json
            .replace('\\', "\\\\")
            .replace('"', "\\\"");
        writeln!(
            body,
            "meter_intervals,meter={METER},series={} value_decimal=\"{}\",value_approx={:?},quality_json=\"{}\",quality_state=\"{}\",source_time=\"{}\" {}",
            reading.series,
            exact,
            approximate,
            quality,
            reading.quality_state,
            reading.source_time,
            reading.interval_end,
        )
        .unwrap();
    }
    body
}

struct Influx {
    client: Client,
    url: Url,
    token: String,
}

struct InfluxQueryResult {
    readings: Vec<Reading>,
    request_count: usize,
    split_retries: usize,
}

fn is_loopback(url: &Url) -> bool {
    matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"))
}

impl Influx {
    fn from_env() -> Result<Self> {
        let token = env::var("INFLUX_PILOT_TOKEN")
            .map_err(|_| "Set INFLUX_PILOT_TOKEN to the pilot database token.")?;
        if token.trim().is_empty() {
            return Err("INFLUX_PILOT_TOKEN is empty.".into());
        }
        let url = Url::parse(
            &env::var("INFLUX_PILOT_URL").unwrap_or_else(|_| "http://127.0.0.1:18181".into()),
        )
        .map_err(|_| "INFLUX_PILOT_URL is not a valid URL.")?;
        if !is_loopback(&url)
            || !matches!(url.scheme(), "http" | "https")
            || !url.username().is_empty()
            || url.password().is_some()
            || url.path() != "/"
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err("INFLUX_PILOT_URL must be a loopback HTTP(S) origin.".into());
        }
        let client = Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .timeout(Duration::from_secs(30))
            .build()?;
        Ok(Self { client, url, token })
    }

    async fn seed(&self, readings: &[Reading]) -> Result<()> {
        let mut endpoint = self.url.join("/api/v3/write_lp")?;
        endpoint
            .query_pairs_mut()
            .append_pair("db", DATABASE)
            .append_pair("precision", "second")
            .append_pair("accept_partial", "false")
            .append_pair("no_sync", "false");
        for (index, batch) in readings.chunks(4_000).enumerate() {
            let response = self
                .client
                .post(endpoint.clone())
                .bearer_auth(&self.token)
                .header("Content-Type", "text/plain; charset=utf-8")
                .body(line_protocol(batch))
                .send()
                .await?;
            if !response.status().is_success() {
                let status = response.status();
                return Err(format!(
                    "InfluxDB write batch {} returned {status}. Check the pilot token and database, then repeat seed.",
                    index + 1
                )
                .into());
            }
        }
        Ok(())
    }

    async fn read(&self, window: &Period, allow_splitting: bool) -> Result<InfluxQueryResult> {
        let endpoint = self.url.join("/api/v3/query_sql")?;
        let mut output = Vec::new();
        let mut request_count = 0;
        let mut split_retries = 0;
        let mut start = window.start;
        let mut width = if allow_splitting {
            MAX_QUERY_DURATION
        } else {
            window.end - window.start
        };
        while start < window.end {
            let end = (start + width).min(window.end);
            let body = json!({
                "db": DATABASE,
                "q": concat!(
                    "SELECT time, series, value_decimal, value_approx, quality_json, quality_state, source_time ",
                    "FROM meter_intervals WHERE meter = $meter AND time > $start AND time <= $end ",
                    "ORDER BY time, series"
                ),
                "format": "json",
                "params": {
                    "meter": METER,
                    "start": start.to_rfc3339_opts(SecondsFormat::Secs, true),
                    "end": end.to_rfc3339_opts(SecondsFormat::Secs, true),
                },
            });
            request_count += 1;
            let response = self
                .client
                .post(endpoint.clone())
                .bearer_auth(&self.token)
                .header("Content-Type", "application/json")
                .body(body.to_string())
                .send()
                .await?;
            let status = response.status();
            let bytes = response.bytes().await?;
            if !status.is_success() {
                let message = String::from_utf8_lossy(&bytes).to_ascii_lowercase();
                if message.contains("parquet") && message.contains("limit") {
                    if allow_splitting && width > TimeDelta::hours(1) {
                        width = width / 2;
                        split_retries += 1;
                        continue;
                    }
                    return Err(format!(
                        "InfluxDB hit the Parquet query file limit for {start} through {end}."
                    )
                    .into());
                }
                return Err(format!(
                    "InfluxDB SQL query for {start} through {end} returned {status}. Check the pilot token and run seed first."
                )
                .into());
            }
            let batch: Vec<InfluxReading> = serde_json::from_slice(&bytes)?;
            for reading in batch {
                output.push(reading.try_into()?);
            }
            start = end;
        }
        Ok(InfluxQueryResult {
            readings: output,
            request_count,
            split_retries,
        })
    }
}

#[derive(Deserialize)]
struct InfluxReading {
    time: String,
    series: String,
    value_decimal: String,
    value_approx: f64,
    quality_json: String,
    quality_state: String,
    source_time: String,
}

impl TryFrom<InfluxReading> for Reading {
    type Error = Box<dyn Error + Send + Sync>;

    fn try_from(raw: InfluxReading) -> Result<Self> {
        let time = DateTime::parse_from_rfc3339(&raw.time)
            .map(|time| time.to_utc())
            .or_else(|_| {
                NaiveDateTime::parse_from_str(&raw.time, "%Y-%m-%dT%H:%M:%S%.f")
                    .map(|time| time.and_utc())
            })?;
        if time.timestamp_subsec_nanos() != 0 {
            return Err(
                "InfluxDB returned a timestamp outside the fixture's second precision.".into(),
            );
        }
        let approximate: f64 = raw.value_decimal.parse()?;
        if !raw.value_approx.is_finite()
            || (raw.value_approx - approximate).abs() > 2.0 * f64::EPSILON * approximate.abs()
        {
            return Err(format!(
                "InfluxDB graph value differs from the exact decimal at {} {}.",
                raw.time, raw.series
            )
            .into());
        }
        Ok(Self {
            interval_end: time.timestamp(),
            series: raw.series,
            value_decimal: BigDecimal::from_str(&raw.value_decimal)?,
            quality_json: raw.quality_json,
            quality_state: raw.quality_state,
            source_time: raw.source_time,
        })
    }
}

async fn mysql_from_env() -> Result<Option<MySqlPool>> {
    let raw = match env::var("PILOT_MYSQL_URL") {
        Ok(raw) => raw,
        Err(env::VarError::NotPresent) => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let url = Url::parse(&raw).map_err(|_| "PILOT_MYSQL_URL is not a valid URL.")?;
    if !is_loopback(&url)
        || url.scheme() != "mysql"
        || url.path() != "/elektrarna_pilot"
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(
            "PILOT_MYSQL_URL must use an isolated loopback MySQL database named elektrarna_pilot."
                .into(),
        );
    }

    let pool = MySqlPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(Duration::from_secs(10))
        .connect(&raw)
        .await
        .map_err(|_| "Could not connect to the isolated MySQL pilot database.")?;
    Ok(Some(pool))
}

async fn seed_mysql(pool: &MySqlPool, readings: &[Reading]) -> Result<()> {
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS influx_pilot_readings (
            interval_end BIGINT NOT NULL,
            series VARCHAR(6) NOT NULL,
            value_decimal DECIMAL(38,18) NOT NULL,
            quality_json VARCHAR(64) NOT NULL,
            quality_state VARCHAR(9) NOT NULL,
            source_time VARCHAR(20) NOT NULL,
            PRIMARY KEY (interval_end, series)
        )",
    )
    .execute(pool)
    .await?;

    for batch in readings.chunks(4_000) {
        let mut query = QueryBuilder::<MySql>::new(
            "INSERT INTO influx_pilot_readings
             (interval_end, series, value_decimal, quality_json, quality_state, source_time) ",
        );
        query.push_values(batch, |mut row, reading| {
            row.push_bind(reading.interval_end)
                .push_bind(&reading.series)
                .push_bind(&reading.value_decimal)
                .push_bind(&reading.quality_json)
                .push_bind(&reading.quality_state)
                .push_bind(&reading.source_time);
        });
        query.push(" ON DUPLICATE KEY UPDATE interval_end = influx_pilot_readings.interval_end");
        query.build().execute(pool).await?;
    }
    Ok(())
}

async fn read_mysql(pool: &MySqlPool, window: &Period) -> Result<Vec<Reading>> {
    let readings = sqlx::query_as(
        "SELECT interval_end, series, value_decimal, quality_json, quality_state, source_time
         FROM influx_pilot_readings WHERE interval_end > ? AND interval_end <= ?
         ORDER BY interval_end, series",
    )
    .bind(window.start.timestamp())
    .bind(window.end.timestamp())
    .fetch_all(pool)
    .await?;
    Ok(readings)
}

fn verify_readings(source: &str, expected: &[Reading], actual: &[Reading]) -> Result<()> {
    for (expected, actual) in expected.iter().zip(actual) {
        if expected != actual {
            return Err(format!(
                "{source} fixture mismatch at {} {}. Returned {} {}.",
                expected.source_time, expected.series, actual.source_time, actual.series
            )
            .into());
        }
    }
    if expected.len() != actual.len() {
        return Err(format!(
            "{source} returned {} readings, expected {}.",
            actual.len(),
            expected.len()
        )
        .into());
    }
    Ok(())
}

fn calculate(window: &Period, readings: &[Reading]) -> Result<Value> {
    let start = window.start.timestamp();
    let end = window.end.timestamp();
    let window = CalculationWindow::new(start, end, INTERVAL_SECONDS)
        .map_err(|error| format!("Calculation window: {error:?}"))?;
    let mut calculators = SERIES.map(|(_, kind)| SeriesCalculator::new(window, kind));
    for reading in readings {
        if reading.interval_end <= start || reading.interval_end > end {
            continue;
        }
        let index = SERIES
            .iter()
            .position(|(name, _)| *name == reading.series)
            .ok_or("Unknown measurement series.")?;
        calculators[index].observe(
            reading.interval_end,
            &reading.value_decimal,
            reading.quality_state == "annotated",
        );
    }

    let balance = energy_balance(&calculators[1], &calculators[0])
        .map_err(|error| format!("Energy balance: {error:?}"))?;
    let mut analysis = serde_json::Map::new();
    analysis.insert("balance".into(), serde_json::to_value(balance)?);
    for ((name, kind), calculator) in SERIES.into_iter().zip(calculators) {
        let mut quality = QualityRollup::new(window, kind);
        quality
            .push(&calculator)
            .map_err(|error| format!("Measurement quality: {error:?}"))?;
        analysis.insert(
            name.into(),
            serde_json::to_value(
                quality
                    .finish()
                    .map_err(|error| format!("Measurement quality: {error:?}"))?,
            )?,
        );
    }
    Ok(Value::Object(analysis))
}

fn compare_windows(
    selected: Period,
    expected: &[Reading],
    influx: &[Reading],
    mysql: Option<&[Reading]>,
) -> Result<()> {
    let benchmarks = [
        ("day", SAMPLE_DAY, SAMPLE_DAY),
        ("spring DST", "2026-03-29", "2026-03-29"),
        ("autumn DST", "2026-10-25", "2026-10-25"),
        ("month", "2026-06-01", "2026-06-30"),
    ];
    let mut windows = Vec::new();
    for (label, from, to) in benchmarks {
        let window = period(from, to)?;
        if selected.start <= window.start
            && window.end <= selected.end
            && (window.start != selected.start || window.end != selected.end)
        {
            windows.push((label, window));
        }
    }
    let year = period(DEFAULT_FROM, DEFAULT_TO)?;
    let label = if selected.start == year.start && selected.end == year.end {
        "year"
    } else {
        "selected period"
    };
    windows.push((label, selected));
    for (label, window) in windows {
        let baseline = calculate(&window, expected)?;
        if calculate(&window, influx)? != baseline {
            return Err(format!("InfluxDB calculation differs for {label}.").into());
        }
        if let Some(readings) = mysql
            && calculate(&window, readings)? != baseline
        {
            return Err(format!("MySQL calculation differs for {label}.").into());
        }
        let balance = &baseline["balance"];
        println!(
            "{label} starting {}: {} matched / {} expected intervals, net import {} kWh",
            window.start.with_timezone(&Ljubljana).date_naive(),
            balance["matchedIntervals"],
            balance["expectedIntervals"],
            balance["available"]["netImportKwh"]
                .as_str()
                .unwrap_or("unavailable"),
        );
    }
    Ok(())
}

async fn run() -> Result<()> {
    let Some((command, window)) = arguments()? else {
        print!("{HELP}");
        return Ok(());
    };
    let influx = Influx::from_env()?;
    let mysql = mysql_from_env().await?;
    let expected = fixture(&window);
    match command {
        Command::Seed => {
            let start = Instant::now();
            influx.seed(&expected).await?;
            println!(
                "InfluxDB persisted {} readings in {:.2?}.",
                expected.len(),
                start.elapsed()
            );
            if let Some(pool) = &mysql {
                let start = Instant::now();
                seed_mysql(pool, &expected).await?;
                println!(
                    "MySQL mirrored {} readings in {:.2?}.",
                    expected.len(),
                    start.elapsed()
                );
            }
        }
        Command::Verify | Command::VerifyNative => {
            let start = Instant::now();
            let InfluxQueryResult {
                readings: influx,
                request_count,
                split_retries,
            } = influx
                .read(&window, matches!(command, Command::Verify))
                .await?;
            verify_readings("InfluxDB", &expected, &influx)?;
            println!(
                "InfluxDB matched {} readings in {:.2?} ({} SQL requests, {} split retries).",
                influx.len(),
                start.elapsed(),
                request_count,
                split_retries
            );
            let mysql = if let Some(pool) = &mysql {
                let start = Instant::now();
                let readings = read_mysql(pool, &window).await?;
                verify_readings("MySQL", &expected, &readings)?;
                println!(
                    "MySQL matched {} readings in {:.2?}.",
                    readings.len(),
                    start.elapsed()
                );
                Some(readings)
            } else {
                None
            };
            compare_windows(window, &expected, &influx, mysql.as_deref())?;
        }
    }
    Ok(())
}

#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixture_preserves_dst_coverage() -> Result<()> {
        for (date, count) in [("2026-03-29", 92), ("2026-10-25", 100)] {
            let window = period(date, date)?;
            let readings = fixture(&window);
            assert_eq!(readings.len(), count * SERIES.len());
            assert_eq!(
                calculate(&window, &readings)?["balance"]["expectedIntervals"],
                count
            );
            assert_eq!(
                readings.last().unwrap().interval_end,
                window.end.timestamp()
            );
        }
        Ok(())
    }

    #[test]
    fn fixture_distinguishes_zeros_missing_annotation_and_invalid_readings() -> Result<()> {
        let window = period(SAMPLE_DAY, SAMPLE_DAY)?;
        let readings = fixture(&window);
        let result = calculate(&window, &readings)?;
        assert_eq!(result["balance"]["expectedIntervals"], 96);
        assert_eq!(result["balance"]["matchedIntervals"], 95);
        assert_eq!(result["import"]["missing"]["intervalCount"], 1);
        assert_eq!(result["export"]["annotated"]["intervalCount"], 1);
        assert_eq!(result["export"]["zeroIntervals"], 44);
        assert_eq!(result["power"]["invalid"]["intervalCount"], 1);
        assert_eq!(
            result["import"]["analysis"]["available"]["energyKwh"],
            "16.485000000000000095"
        );
        Ok(())
    }

    #[test]
    fn fixture_protocol_preserves_the_decimal_and_source_time() -> Result<()> {
        let window = period(SAMPLE_DAY, SAMPLE_DAY)?;
        let readings = fixture(&window);
        let body = line_protocol(&readings);
        assert!(body.contains("value_decimal=\"0.110000000000000001\""));
        assert!(body.contains("quality_json=\"[\\\"pilot-quality\\\"]\""));
        assert!(body.contains("source_time=\"2026-06-17T22:15:00Z\""));
        assert_eq!(body.lines().count(), readings.len());
        Ok(())
    }

    #[test]
    fn month_and_year_preserve_exact_invocation_windows() -> Result<()> {
        for (from, to, count) in [
            ("2026-06-01", "2026-06-30", 2_880),
            (DEFAULT_FROM, DEFAULT_TO, 35_040),
        ] {
            let window = period(from, to)?;
            let readings = fixture(&window);
            let result = calculate(&window, &readings)?;
            assert_eq!(readings.len(), count * SERIES.len() - 1);
            assert_eq!(result["balance"]["expectedIntervals"], count);
            assert_eq!(result["balance"]["matchedIntervals"], count - 1);
        }
        Ok(())
    }
}
