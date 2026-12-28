use std::{sync::OnceLock, time::Duration};

use chrono::{DateTime, NaiveDateTime, SecondsFormat, Utc};
use futures_util::{StreamExt, stream::BoxStream};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{
    Executor, PgConnection, Postgres,
    types::{BigDecimal, Json},
};

pub(crate) struct Reading {
    pub id: u64,
    pub reading_type: String,
    pub cas_utc: NaiveDateTime,
    pub vrednost: BigDecimal,
    pub reading_qualities: Option<Json<Value>>,
}

struct Influx {
    client: reqwest::Client,
    url: reqwest::Url,
    token: String,
    database: String,
}

static INFLUX: OnceLock<Influx> = OnceLock::new();
type StoreError = Box<dyn std::error::Error + Send + Sync>;

pub(crate) fn configure() -> Result<(), StoreError> {
    let url = reqwest::Url::parse(&std::env::var("INFLUX_URL")?)?;
    let token = std::env::var("INFLUX_TOKEN")?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || token.is_empty()
    {
        return Err("Invalid InfluxDB configuration".into());
    }
    let database =
        std::env::var("INFLUX_DATABASE").unwrap_or_else(|_| "elektrarna_measurements".into());
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(12))
        .build()?;
    INFLUX
        .set(Influx {
            client,
            url,
            token,
            database,
        })
        .map_err(|_| "InfluxDB already configured".into())
}

pub(crate) async fn check() -> Result<(), StoreError> {
    let store = influx()?;
    store
        .client
        .get(store.url.join("/health")?)
        .bearer_auth(&store.token)
        .send()
        .await?
        .error_for_status()?;
    Ok(())
}

fn influx() -> Result<&'static Influx, StoreError> {
    INFLUX.get().ok_or_else(|| "InfluxDB is unavailable".into())
}

tokio::task_local! { static SNAPSHOT: (i64, Vec<i64>); }

pub(crate) async fn with_snapshot<T>(
    meter: i64,
    versions: Vec<i64>,
    task: impl Future<Output = T>,
) -> T {
    SNAPSHOT.scope((meter, versions), task).await
}

#[derive(Deserialize)]
struct InfluxRow {
    reading_id: String,
    register: String,
    time: NaiveDateTime,
    value_decimal: String,
    quality_json: String,
}

async fn read_window(
    meter: i64,
    versions: &[i64],
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    registers: &[&str],
) -> Result<Vec<Reading>, StoreError> {
    let store = influx()?;
    let allowed = versions
        .iter()
        .map(|version| format!("'{version}'"))
        .collect::<Vec<_>>()
        .join(",");
    let query = format!(
        "SELECT reading_id, register, time, value_decimal, quality_json FROM (\
         SELECT reading_id, register, time, value_decimal, quality_json, row_number() OVER (\
           PARTITION BY register,time ORDER BY CAST(revision AS BIGINT) DESC) AS position \
         FROM measurement_intervals WHERE meter_id=$meter AND revision IN ({allowed}) \
         AND time > $from AND time <= $to) WHERE position=1"
    );
    let response = store.client.post(store.url.join("/api/v3/query_sql")?)
        .bearer_auth(&store.token)
        .json(&json!({"db":store.database, "q":query, "format":"json",
            "params":{"meter":meter.to_string(),"from":from.to_rfc3339_opts(SecondsFormat::Secs,true),
                      "to":to.to_rfc3339_opts(SecondsFormat::Secs,true)}}))
        .send().await?.error_for_status()?.json::<Vec<InfluxRow>>().await?;
    let mut readings = Vec::new();
    for row in response {
        if registers.is_empty() || registers.contains(&row.register.as_str()) {
            let quality = serde_json::from_str::<Value>(&row.quality_json)?;
            readings.push(Reading {
                id: row.reading_id.parse()?,
                reading_type: row.register,
                cas_utc: row.time,
                vrednost: row.value_decimal.parse()?,
                reading_qualities: (!quality.is_null()).then_some(Json(quality)),
            });
        }
    }
    readings.sort_unstable_by_key(|row| (row.cas_utc, row.id));
    Ok(readings)
}

pub(crate) fn readings<'a>(
    executor: impl Executor<'a, Database = Postgres> + 'a,
    meter: i64,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    registers: &'a [&'a str],
) -> BoxStream<'a, Result<Reading, StoreError>> {
    async_stream::try_stream! {
        let versions = match SNAPSHOT.try_with(|(id, versions)| (*id == meter).then(|| versions.clone())) {
            Ok(Some(versions)) => versions,
            _ => sqlx::query_scalar("SELECT version FROM measurement_versions WHERE meter_id=$1 ORDER BY version")
                .bind(meter).fetch_all(executor).await?,
        };
        let mut start = from;
        let mut window_days = 7;
        while start < to && !versions.is_empty() {
            let mut end = (start + chrono::Duration::days(window_days)).min(to);
            let rows = match read_window(meter,&versions,start,end,registers).await {
                Ok(rows) => rows,
                Err(_) if end - start > chrono::Duration::days(1) => {
                    window_days = 1;
                    end = start + chrono::Duration::days(1);
                    read_window(meter,&versions,start,end,registers).await?
                }
                Err(error) => Err(error)?,
            };
            for row in rows { yield row; }
            start = end;
        }
    }.boxed()
}

fn escaped(value: &str, extra: &[char]) -> String {
    let mut out = String::new();
    for ch in value.chars() {
        if ch == '\\' || extra.contains(&ch) {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

pub(crate) async fn write(
    db: &mut PgConnection,
    meter: i64,
    values: &[crate::moj_elektro::provider::Reading],
) -> Result<(), StoreError> {
    use std::fmt::Write;
    if values.is_empty() {
        return Ok(());
    }
    sqlx::query("SELECT id FROM merilna_mesta WHERE id=$1 FOR UPDATE")
        .bind(meter)
        .fetch_one(&mut *db)
        .await?;
    let revision: i64 = sqlx::query_scalar("SELECT nextval('measurement_revision_seq')")
        .fetch_one(&mut *db)
        .await?;
    let store = influx()?;
    let mut bounds = std::collections::BTreeMap::new();
    for batch in values.chunks(4000) {
        let ids: Vec<i64> = sqlx::query_scalar(
            "SELECT nextval('measurement_reading_id_seq') FROM generate_series(1,$1)",
        )
        .bind(batch.len() as i32)
        .fetch_all(&mut *db)
        .await?;
        let mut content = String::new();
        for (row, id) in batch.iter().zip(ids) {
            let exact = row.value.to_plain_string();
            let approximate: f64 = exact.parse()?;
            let quality = serde_json::to_string(&row.qualities)?;
            if row.original.contains(['\n', '\r']) || !approximate.is_finite() {
                return Err("Invalid measurement payload".into());
            }
            writeln!(
                content,
                "measurement_intervals,meter_id={meter},register={},revision={revision} reading_id=\"{id}\",source_time=\"{}\",value_decimal=\"{exact}\",quality_json=\"{}\",value_approx={approximate:?} {}",
                escaped(row.register, &[' ', ',', '=']),
                escaped(&row.original, &['"']),
                escaped(&quality, &['"']),
                row.utc.and_utc().timestamp()
            )?;
            let range = bounds.entry(&row.register).or_insert((row.utc, row.utc));
            range.0 = range.0.min(row.utc);
            range.1 = range.1.max(row.utc);
        }
        let mut url = store.url.join("/api/v3/write_lp")?;
        url.query_pairs_mut()
            .append_pair("db", &store.database)
            .append_pair("precision", "second")
            .append_pair("accept_partial", "false")
            .append_pair("no_sync", "false");
        store
            .client
            .post(url)
            .bearer_auth(&store.token)
            .header("content-type", "text/plain")
            .body(content)
            .send()
            .await?
            .error_for_status()?;
    }
    // A failed transaction never publishes its sequence number. Readers cannot observe partial writes.
    sqlx::query("INSERT INTO measurement_versions (meter_id,version) VALUES ($1,$2)")
        .bind(meter)
        .bind(revision)
        .execute(&mut *db)
        .await?;
    for (register, (first, last)) in bounds {
        sqlx::query("INSERT INTO measurement_ranges (meter_id,register,first_time,last_time) VALUES ($1,$2,$3,$4)
            ON CONFLICT (meter_id,register) DO UPDATE SET first_time=least(measurement_ranges.first_time,EXCLUDED.first_time),
            last_time=greatest(measurement_ranges.last_time,EXCLUDED.last_time)")
            .bind(meter).bind(register).bind(first).bind(last).execute(&mut *db).await?;
    }
    sqlx::query("UPDATE merilna_mesta SET measurements_revision=gen_random_uuid() WHERE id=$1")
        .bind(meter)
        .execute(&mut *db)
        .await?;
    Ok(())
}
