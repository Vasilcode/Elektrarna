use chrono::{Days, NaiveDate, NaiveDateTime, Utc};
use serde::Serialize;
use sqlx::{FromRow, PgConnection, PgPool, };
use zeroize::Zeroizing;

use super::{Provider, ProviderError, TokenKey, last_full_day, provider::Reading};

const LEASE_MINUTES: i64 = 30;
const PROVIDER_CHUNK_DAYS: u64 = 14;
const RECENT_REFRESH_DAYS: u64 = 7;
pub(super) const MAX_METERS: i64 = 20;

#[derive(FromRow)]
pub struct Connection {
    pub meter_id: i64,
    pub eimm: String,
    pub gsrn: String,
    pub encrypted_token: Option<Vec<u8>>,
    pub next_refresh_at: Option<NaiveDateTime>,
    pub last_import_id: Option<i64>,
}

#[derive(FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    pub meter_id: i64,
    pub eimm: String,
    pub auto_refresh: bool,
    pub from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
    pub processed_through: Option<NaiveDate>,
    pub readings: Option<i64>,
    pub status: Option<String>,
    pub message: Option<String>,
    #[serde(skip)]
    pub(crate) latest: Option<NaiveDateTime>,
    #[serde(skip)]
    pub(crate) last_reading_utc: Option<NaiveDateTime>,
    #[serde(skip)]
    pub(crate) last_success_at: Option<NaiveDateTime>,
}

pub struct Job {
    pub meter_id: i64,
    pub id: i64,
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub eimm: String,
    pub gsrn: String,
    pub token: reqwest::header::HeaderValue,
    pub scheduled: bool,
}

#[derive(Debug)]
pub enum StoreError {
    NotFound,
    Busy,
    NeedsToken,
    IdentityChanged,
    TooManyMeters,
    Unavailable,
}

impl From<sqlx::Error> for StoreError {
    fn from(_error: sqlx::Error) -> Self {
        #[cfg(test)]
        eprintln!("{_error}");
        Self::Unavailable
    }
}

pub async fn overview(pool: &PgPool, owner: &str) -> Result<Vec<Overview>, StoreError> {
    Ok(sqlx::query_as(
        "SELECT c.meter_id, c.eimm, (c.next_refresh_at IS NOT NULL AND c.encrypted_token IS NOT NULL) AS auto_refresh, \
         u.datum_od AS \"from\", u.datum_do AS \"to\", u.obdelano_do AS processed_through, u.stevilo_meritev AS readings, \
         CASE WHEN u.status='v_teku' AND u.zacetek <= (CURRENT_TIMESTAMP AT TIME ZONE 'UTC') - INTERVAL '30 minutes' THEN 'prekinjen' ELSE u.status END AS status, \
         u.napaka AS message, c.last_success_at, u.last_reading_utc, \
         (SELECT MAX(m.last_time) FROM measurement_ranges m WHERE m.meter_id=c.meter_id) AS latest \
         FROM moj_elektro_connections c LEFT JOIN uvozi u ON u.id=c.last_import_id \
         WHERE c.user_id=$1 ORDER BY c.meter_id",
    ).bind(owner).fetch_all(pool).await?)
}

const SELECT_CONNECTION: &str = "SELECT meter_id, eimm, gsrn, encrypted_token, next_refresh_at, last_import_id \
    FROM moj_elektro_connections";

pub async fn link(
    pool: &PgPool,
    owner: &str,
    eimm: &str,
    gsrn: &str,
    (from, to): (NaiveDate, NaiveDate),
    token: reqwest::header::HeaderValue,
    save: Option<&TokenKey>,
) -> Result<Job, StoreError> {
    let mut tx = pool.begin().await?;
    sqlx::query_scalar::<_, String>("SELECT id FROM users WHERE id=$1 FOR UPDATE")
        .bind(owner)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(StoreError::NotFound)?;
    let previous: Option<Connection> = sqlx::query_as(&format!(
        "{SELECT_CONNECTION} WHERE user_id=$1 AND eimm=$2 FOR UPDATE"
    ))
    .bind(owner)
    .bind(eimm)
    .fetch_optional(&mut *tx)
    .await?;
    let conn = if let Some(conn) = previous {
        if conn.gsrn != gsrn {
            return Err(StoreError::IdentityChanged);
        }
        conn
    } else {
        if owned_meters(&mut tx, owner).await? >= MAX_METERS {
            return Err(StoreError::TooManyMeters);
        }
        let meter_id = create_meter(&mut tx, owner, &format!("Merilno mesto {eimm}")).await?;
        sqlx::query(
            "INSERT INTO moj_elektro_connections (meter_id, user_id, eimm, gsrn) VALUES ($1,$2,$3,$4)",
        )
        .bind(meter_id)
        .bind(owner)
        .bind(eimm)
        .bind(gsrn)
        .execute(&mut *tx)
        .await?;
        Connection {
            meter_id,
            eimm: eimm.into(),
            gsrn: gsrn.into(),
            encrypted_token: None,
            next_refresh_at: None,
            last_import_id: None,
        }
    };
    let encrypted = save
        .map(|key| key.seal(conn.meter_id, token.as_bytes()))
        .transpose()
        .map_err(|_| StoreError::Unavailable)?;
    let job = claim(&mut tx, conn, from, to, token, false).await?;
    sqlx::query(
        "UPDATE moj_elektro_connections SET encrypted_token=$1, \
         next_refresh_at=CASE WHEN $2::bytea IS NULL THEN NULL ELSE (CURRENT_TIMESTAMP AT TIME ZONE 'UTC') + INTERVAL '1 day' END WHERE meter_id=$3",
    )
    .bind(&encrypted)
    .bind(&encrypted)
    .bind(job.meter_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(job)
}

pub(super) async fn owned_meters(db: &mut PgConnection, owner: &str) -> Result<i64, StoreError> {
    Ok(
        sqlx::query_scalar("SELECT COUNT(*) FROM merilna_mesta WHERE owner_user_id=$1")
            .bind(owner)
            .fetch_one(&mut *db)
            .await?,
    )
}

pub(super) async fn create_meter(
    db: &mut PgConnection,
    owner: &str,
    name: &str,
) -> Result<i64, StoreError> {
    let customer: i64 = sqlx::query_scalar("INSERT INTO narocniki (naziv) VALUES ('Moj Elektro') RETURNING id")
        .fetch_one(&mut *db).await?;
    Ok(sqlx::query_scalar("INSERT INTO merilna_mesta (usage_point, narocnik_id, naziv, owner_user_id)
        VALUES ('me:' || gen_random_uuid()::text, $1, $2, $3) RETURNING id")
        .bind(customer).bind(name).bind(owner).fetch_one(&mut *db).await?)

}

async fn claim(
    db: &mut PgConnection,
    conn: Connection,
    from: NaiveDate,
    to: NaiveDate,
    token: reqwest::header::HeaderValue,
    scheduled: bool,
) -> Result<Job, StoreError> {
    if let Some(id) = conn.last_import_id {
        let active: bool = sqlx::query_scalar(
            "SELECT status='v_teku' AND zacetek > (CURRENT_TIMESTAMP AT TIME ZONE 'UTC') - ($1::bigint * INTERVAL '1 minute') FROM uvozi WHERE id=$2",
        ).bind(LEASE_MINUTES).bind(id).fetch_one(&mut *db).await?;
        if active {
            return Err(StoreError::Busy);
        }
        sqlx::query("UPDATE uvozi SET status='prekinjen', konec=(CURRENT_TIMESTAMP AT TIME ZONE 'UTC') WHERE id=$1 AND status='v_teku'")
            .bind(id).execute(&mut *db).await?;
    }
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO uvozi (merilno_mesto_id, datum_od, datum_do) VALUES ($1,$2,$3) RETURNING id",
    ).bind(conn.meter_id).bind(from).bind(to).fetch_one(&mut *db).await?;

    sqlx::query("UPDATE moj_elektro_connections SET last_import_id=$1 WHERE meter_id=$2")
        .bind(id)
        .bind(conn.meter_id)
        .execute(&mut *db)
        .await?;
    Ok(Job {
        meter_id: conn.meter_id,
        id,
        from,
        to,
        eimm: conn.eimm,
        gsrn: conn.gsrn,
        token,
        scheduled,
    })
}

pub async fn import(
    pool: &PgPool,
    owner: &str,
    meter: i64,
    from: NaiveDate,
    to: NaiveDate,
    token: Option<reqwest::header::HeaderValue>,
    key: Option<&TokenKey>,
) -> Result<Job, StoreError> {
    let mut tx = pool.begin().await?;
    let conn: Connection = sqlx::query_as(&format!(
        "{SELECT_CONNECTION} WHERE user_id=$1 AND meter_id=$2 FOR UPDATE"
    ))
    .bind(owner)
    .bind(meter)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(StoreError::NotFound)?;
    let token = token
        .ok_or(StoreError::NeedsToken)
        .or_else(|_| stored_token(&conn, key))?;
    let job = claim(&mut tx, conn, from, to, token, false).await?;
    tx.commit().await?;
    Ok(job)
}

fn stored_token(
    conn: &Connection,
    key: Option<&TokenKey>,
) -> Result<reqwest::header::HeaderValue, StoreError> {
    let (Some(key), Some(data)) = (key, &conn.encrypted_token) else {
        return Err(StoreError::NeedsToken);
    };
    let decrypted = key
        .open(conn.meter_id, data)
        .map_err(|_| StoreError::NeedsToken)?;
    header_token(&decrypted).ok_or(StoreError::NeedsToken)
}

pub fn header_token(value: &[u8]) -> Option<reqwest::header::HeaderValue> {
    if value.is_empty() || value.len() > 4096 || value.iter().any(|b| !b.is_ascii_graphic()) {
        return None;
    }
    let mut header = reqwest::header::HeaderValue::from_bytes(value).ok()?;
    header.set_sensitive(true);
    Some(header)
}

pub async fn stop(
    pool: &PgPool,
    owner: &str,
    meter: i64,
    disconnect: bool,
) -> Result<(), StoreError> {
    let mut tx = pool.begin().await?;
    let conn: Connection = sqlx::query_as(&format!(
        "{SELECT_CONNECTION} WHERE user_id=$1 AND meter_id=$2 FOR UPDATE"
    ))
    .bind(owner)
    .bind(meter)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(StoreError::NotFound)?;
    if let Some(id) = conn.last_import_id {
        sqlx::query("UPDATE uvozi SET status='preklican', konec=(CURRENT_TIMESTAMP AT TIME ZONE 'UTC') WHERE id=$1 AND status='v_teku'")
            .bind(id).execute(&mut *tx).await?;
    }
    if disconnect {
        sqlx::query("UPDATE moj_elektro_connections SET encrypted_token=NULL, next_refresh_at=NULL WHERE meter_id=$1")
            .bind(meter).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(())
}

pub async fn due_meters(pool: &PgPool) -> Result<Vec<i64>, StoreError> {
    Ok(sqlx::query_scalar(
        "SELECT meter_id FROM moj_elektro_connections WHERE next_refresh_at<=(CURRENT_TIMESTAMP AT TIME ZONE 'UTC') \
         AND encrypted_token IS NOT NULL ORDER BY next_refresh_at LIMIT 32",
    )
    .fetch_all(pool)
    .await?)
}

pub async fn scheduled(
    pool: &PgPool,
    meter: i64,
    key: &TokenKey,
) -> Result<Option<Job>, StoreError> {
    let mut tx = pool.begin().await?;
    let Some(conn): Option<Connection> =
        sqlx::query_as(&format!("{SELECT_CONNECTION} WHERE meter_id=$1 FOR UPDATE"))
            .bind(meter)
            .fetch_optional(&mut *tx)
            .await?
    else {
        return Ok(None);
    };
    if conn
        .next_refresh_at
        .is_none_or(|due| due > Utc::now().naive_utc())
    {
        return Ok(None);
    }
    let token = match stored_token(&conn, Some(key)) {
        Ok(token) => token,
        Err(_) => {
            sqlx::query("UPDATE moj_elektro_connections SET next_refresh_at=(CURRENT_TIMESTAMP AT TIME ZONE 'UTC')+INTERVAL '1 day' WHERE meter_id=$1")
                .bind(meter).execute(&mut *tx).await?;
            tx.commit().await?;
            return Err(StoreError::NeedsToken);
        }
    };
    let latest = last_full_day();
    let recent_start = latest - Days::new(RECENT_REFRESH_DAYS - 1);
    let first_import = sqlx::query_scalar::<_, NaiveDate>(
        "SELECT datum_od FROM uvozi WHERE merilno_mesto_id=$1 ORDER BY id LIMIT 1",
    )
    .bind(meter)
    .fetch_optional(&mut *tx)
    .await?;
    let start = first_import.unwrap_or(recent_start).min(recent_start);
    let fetched = sqlx::query_as::<_, (NaiveDate, NaiveDate)>(
        "SELECT datum_od, obdelano_do FROM uvozi \
         WHERE merilno_mesto_id=$1 AND datum_od<$2 AND obdelano_do>=$3 ORDER BY datum_od",
    )
    .bind(meter)
    .bind(recent_start)
    .bind(start)
    .fetch_all(&mut *tx)
    .await?;
    let (from, to) = scheduled_window(start, latest, fetched);
    let job = claim(&mut tx, conn, from, to, token, true).await?;
    sqlx::query("UPDATE moj_elektro_connections SET next_refresh_at=(CURRENT_TIMESTAMP AT TIME ZONE 'UTC')+INTERVAL '30 minutes' WHERE meter_id=$1")
        .bind(meter).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(Some(job))
}

pub(super) fn scheduled_window(
    start: NaiveDate,
    latest: NaiveDate,
    fetched: impl IntoIterator<Item = (NaiveDate, NaiveDate)>,
) -> (NaiveDate, NaiveDate) {
    let recent_start = latest - Days::new(RECENT_REFRESH_DAYS - 1);
    let mut next = start.min(recent_start);
    for (from, through) in fetched {
        if from > next {
            break;
        }
        if through >= recent_start {
            return (recent_start, latest);
        }
        if through >= next {
            next = through.succ_opt().expect("validated date");
        }
    }
    (
        next,
        (next + Days::new(PROVIDER_CHUNK_DAYS - 1)).min(latest),
    )
}

pub async fn active(pool: &PgPool, job: &Job) -> Result<bool, StoreError> {
    Ok(
        sqlx::query_scalar::<_, bool>("SELECT status='v_teku' FROM uvozi WHERE id=$1")
            .bind(job.id)
            .fetch_one(pool)
            .await?,
    )
}

pub async fn save(
    pool: &PgPool,
    job: &Job,
    to: NaiveDate,
    readings: &[Reading],
) -> Result<bool, StoreError> {
    let mut tx = pool.begin().await?;
    let active: bool =
        sqlx::query_scalar("SELECT status='v_teku' FROM uvozi WHERE id=$1 FOR UPDATE")
            .bind(job.id)
            .fetch_one(&mut *tx)
            .await?;
    if !active {
        return Ok(false);
    }
    write_readings(&mut tx, job.meter_id, readings).await?;
    let last_reading = readings
        .iter()
        .filter(|reading| reading.value >= 0)
        .map(|reading| reading.utc)
        .max();
    sqlx::query(
        "UPDATE uvozi SET obdelano_do=$1, stevilo_meritev=stevilo_meritev+$2, \
         last_reading_utc=COALESCE(GREATEST(last_reading_utc, $3), last_reading_utc, $4) WHERE id=$5",
    )
    .bind(to)
    .bind(readings.len() as i64)
    .bind(last_reading)
    .bind(last_reading)
    .bind(job.id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(true)
}

pub(super) async fn write_readings(
    db: &mut PgConnection,
    meter_id: i64,
    readings: &[Reading],
) -> Result<(), StoreError> {
    crate::infrastructure::measurement_store::write(db, meter_id, readings).await.map_err(|error| {
        tracing::warn!(%error, "Meritev ni mogoče zapisati v InfluxDB.");
        StoreError::Unavailable
    })

}

pub async fn finish(
    pool: &PgPool,
    job: &Job,
    outcome: Result<(), JobError>,
) -> Result<(), StoreError> {
    let mut tx = pool.begin().await?;
    sqlx::query_scalar::<_, i64>(
        "SELECT meter_id FROM moj_elektro_connections WHERE meter_id=$1 FOR UPDATE",
    )
    .bind(job.meter_id)
    .fetch_one(&mut *tx)
    .await?;
    let message = outcome.as_ref().err().map(JobError::message);
    let changed = sqlx::query(
        "UPDATE uvozi SET status=CASE WHEN $1::text IS NOT NULL THEN 'napaka' WHEN stevilo_meritev=0 THEN 'prazno' ELSE 'uspesen' END, \
         konec=(CURRENT_TIMESTAMP AT TIME ZONE 'UTC'), napaka=$2 WHERE id=$3 AND status='v_teku'",
    ).bind(message).bind(message).bind(job.id).execute(&mut *tx).await?.rows_affected();
    if changed == 1 {
        if outcome.is_ok() {
            let refresh_after_seconds = if job.scheduled && job.to < last_full_day() {
                3600
            } else {
                86400
            };
            sqlx::query("UPDATE moj_elektro_connections SET last_success_at=(CURRENT_TIMESTAMP AT TIME ZONE 'UTC'), \
                next_refresh_at=CASE WHEN next_refresh_at IS NULL THEN NULL ELSE (CURRENT_TIMESTAMP AT TIME ZONE 'UTC')+($1::bigint * INTERVAL '1 second') END WHERE meter_id=$2")
                .bind(refresh_after_seconds).bind(job.meter_id).execute(&mut *tx).await?;
        } else if job.scheduled {
            let retry = match outcome {
                Err(JobError::Provider(ProviderError::RateLimited(seconds))) => {
                    seconds.max(60) as i64
                }
                Err(JobError::Provider(ProviderError::InvalidToken | ProviderError::Forbidden)) => {
                    sqlx::query("UPDATE moj_elektro_connections SET encrypted_token=NULL, next_refresh_at=NULL WHERE meter_id=$1")
                        .bind(job.meter_id).execute(&mut *tx).await?;
                    tx.commit().await?;
                    return Ok(());
                }
                _ => 3600,
            };
            sqlx::query("UPDATE moj_elektro_connections SET next_refresh_at=(CURRENT_TIMESTAMP AT TIME ZONE 'UTC')+($1::bigint * INTERVAL '1 second') WHERE meter_id=$2")
                .bind(retry).bind(job.meter_id).execute(&mut *tx).await?;
        }
    }
    tx.commit().await?;
    Ok(())
}

#[derive(Debug)]
pub enum JobError {
    Provider(ProviderError),
    Storage,
    Timeout,
}

impl JobError {
    pub fn message(&self) -> &'static str {
        match self {
            Self::Provider(ProviderError::InvalidToken | ProviderError::Forbidden) => {
                "Moj Elektro ni dovolil prenosa. Preverite žeton in dostop do merilnega mesta."
            }
            Self::Provider(ProviderError::RateLimited(_)) => {
                "Moj Elektro trenutno omejuje prenose. Poskusite znova pozneje."
            }
            Self::Provider(ProviderError::Unavailable) => {
                "Moj Elektro trenutno ni dosegljiv. Poskusite znova pozneje."
            }
            Self::Provider(ProviderError::InvalidResponse) => {
                "Moj Elektro je vrnil podatke v nepričakovani obliki. Ta del uvoza ni bil shranjen."
            }
            Self::Storage | Self::Timeout => {
                "Uvoz se je ustavil. Že shranjene meritve so na voljo. Uvoz lahko ponovite."
            }
        }
    }
}

pub async fn run(pool: &PgPool, provider: &Provider, job: &Job) -> Result<(), JobError> {
    let mut from = job.from;
    while from <= job.to {
        if !active(pool, job).await.map_err(|_| JobError::Storage)? {
            break;
        }
        let to = (from + Days::new(PROVIDER_CHUNK_DAYS - 1)).min(job.to);
        let Some(readings) = read_chunk(pool, provider, job, from, to).await? else {
            break;
        };
        if !save(pool, job, to, &readings)
            .await
            .map_err(|_| JobError::Storage)?
        {
            break;
        }
        from = to.succ_opt().expect("validated date");
        if from <= job.to {
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        }
    }
    Ok(())
}

async fn read_chunk(
    pool: &PgPool,
    provider: &Provider,
    job: &Job,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Option<Vec<Reading>>, JobError> {
    let response = provider
        .read(&job.eimm, &job.gsrn, from, to, &job.token)
        .await;
    let retry_seconds = match response {
        Err(ProviderError::Unavailable) => 2,
        Err(ProviderError::RateLimited(seconds)) if seconds <= 30 => seconds,
        _ => return response.map(Some).map_err(JobError::Provider),
    };
    tokio::time::sleep(std::time::Duration::from_secs(retry_seconds)).await;
    if !active(pool, job).await.map_err(|_| JobError::Storage)? {
        return Ok(None);
    }
    provider
        .read(&job.eimm, &job.gsrn, from, to, &job.token)
        .await
        .map(Some)
        .map_err(JobError::Provider)
}

pub fn supplied_token(value: String) -> Option<reqwest::header::HeaderValue> {
    let value = Zeroizing::new(value);
    header_token(value.trim().as_bytes())
}
