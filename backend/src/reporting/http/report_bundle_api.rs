use super::report_api;
use crate::{
    authentication::integrity::SigningKey,
    measurement_api::{access::Viewer, analytics, measurements, models::ErrorResponse},
};
use axum::{
    Extension, Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use backend::calculations::{finance_report, periods};
use backend::reporting::{
    report_bundle::{
        self as b, Bundle, HeatCell, Plot, ReportEdition, ReportProfile, Section, SectionOverview,
    },
    reports::{Grouping, ReportData, SignedReport},
};
use chrono::{DateTime, Duration, NaiveDateTime, SecondsFormat, Timelike, Utc};
use chrono_tz::Europe::Ljubljana;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool, postgres::PgPoolOptions};
use std::time;
use tokio::sync::Semaphore;

type ApiError = (StatusCode, Json<ErrorResponse>);
fn err(code: StatusCode, text: &'static str) -> ApiError {
    (code, Json(ErrorResponse { error: text }))
}
static PREPARING: Semaphore = Semaphore::const_new(1);
const MAX_SNAPSHOT_COUNT: i64 = 64;
const MAX_SNAPSHOT_BYTES: usize = 16 * 1024 * 1024;
const MAX_STORAGE_BYTES: u64 = 32 * 1024 * 1024;

struct PreparedSnapshot {
    snapshot: SignedReport,
    payload: Vec<u8>,
    expires_at: NaiveDateTime,
}

async fn remove_expired(connection: &mut PgConnection) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM prepared_report_bundles WHERE bundle_id IN (SELECT bundle_id FROM prepared_report_bundles WHERE expires_at<=(CURRENT_TIMESTAMP AT TIME ZONE 'UTC') ORDER BY expires_at LIMIT $1)")
        .bind(MAX_SNAPSHOT_COUNT)
        .execute(connection)
        .await?;
    Ok(())
}

pub fn start_expiry_cleanup(pool: PgPool) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(time::Duration::from_secs(60));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            interval.tick().await;
            let result = async { remove_expired(&mut *pool.acquire().await?).await }.await;
            if result.is_err() {
                tracing::warn!("Poteklih poročil ni bilo mogoče odstraniti.");
            }
        }
    });
}

async fn persist(
    pool: &PgPool,
    requester: Option<&str>,
    prepared: PreparedSnapshot,
) -> Result<Json<SignedReport>, ApiError> {
    let write_error = |_| {
        err(
            StatusCode::SERVICE_UNAVAILABLE,
            "Poročila trenutno ni mogoče shraniti za prenos.",
        )
    };
    let report = &prepared.snapshot.report;
    let edition = report.edition.as_ref().expect("prepared report edition");
    let mut tx = pool.begin().await.map_err(write_error)?;
    sqlx::query("SELECT id FROM prepared_report_bundle_lock WHERE id=1 FOR UPDATE")
        .fetch_one(&mut *tx)
        .await
        .map_err(write_error)?;
    remove_expired(&mut tx).await.map_err(write_error)?;
    let (count, used_bytes): (i64, i64) = sqlx::query_as(
        "SELECT COUNT(*), COALESCE(SUM(payload_bytes),0) FROM prepared_report_bundles",
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(write_error)?;
    if count >= MAX_SNAPSHOT_COUNT || used_bytes + prepared.payload.len() as i64 > MAX_STORAGE_BYTES as i64
    {
        return Err(err(
            StatusCode::TOO_MANY_REQUESTS,
            "Prostor za pripravljena poročila je zaseden. Poskusite pozneje.",
        ));
    }
    sqlx::query(
        "INSERT INTO prepared_report_bundles (bundle_id,meter_id,requester_user_id,profile,expires_at,payload) VALUES ($1,$2,$3,$4,$5,$6)",
    )
    .bind(&edition.bundle_id)
    .bind(report.meter.id)
    .bind(requester)
    .bind(edition.profile.as_str())
    .bind(prepared.expires_at)
    .bind(&prepared.payload)
    .execute(&mut *tx)
    .await
    .map_err(write_error)?;
    tx.commit().await.map_err(write_error)?;
    Ok(Json(prepared.snapshot))
}

pub async fn get(
    pool: &PgPool,
    key: &SigningKey,
    requester: Option<&str>,
    report: &ReportData,
) -> Result<Option<Bundle>, ApiError> {
    let Some(edition) = &report.edition else {
        return Ok(None);
    };
    let payload: Vec<u8> = sqlx::query_scalar(
        "SELECT payload FROM prepared_report_bundles WHERE bundle_id=$1 AND meter_id=$2 \
         AND requester_user_id IS NOT DISTINCT FROM $3 AND profile=$4 AND expires_at>(CURRENT_TIMESTAMP AT TIME ZONE 'UTC')",
    )
    .bind(&edition.bundle_id)
    .bind(report.meter.id)
    .bind(requester)
    .bind(edition.profile.as_str())
    .fetch_optional(pool)
    .await
    .map_err(|_| {
        err(
            StatusCode::SERVICE_UNAVAILABLE,
            "Poročila trenutno ni mogoče prebrati.",
        )
    })?
    .ok_or_else(|| {
        err(
            StatusCode::GONE,
            "Podrobno poročilo je poteklo. Pripravite ga znova.",
        )
    })?;
    if !key.verify_report(&payload, &edition.bundle_id) {
        return Err(err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Poročila ni mogoče prebrati.",
        ));
    }
    serde_json::from_slice::<Bundle>(&payload)
        .map(Some)
        .map_err(|_| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Poročila ni mogoče prebrati.",
            )
        })
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PrepareInput {
    from: String,
    to: String,
    grouping: Grouping,
    profile: ReportProfile,
    threshold_kw: String,
    start_hour: u8,
    end_hour: u8,
    detail_date: String,
    analysis_from: String,
    analysis_to: String,
    comparison_from: Option<String>,
    comparison_to: Option<String>,
    finance: Option<Value>,
    season_comparison: Option<SeasonComparison>,
    sections: Option<Vec<ReportSection>>,
}
#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
enum ReportSection {
    Quality,
    Night,
    Patterns,
    Insights,
    Heatmap,
    Duration,
    Profile,
    Seasons,
    Comparison,
    SeasonComparison,
    Finance,
}
impl ReportSection {
    fn requires_pro(self) -> bool {
        matches!(
            self,
            Self::Heatmap
                | Self::Profile
                | Self::Seasons
                | Self::Comparison
                | Self::SeasonComparison
                | Self::Finance
        )
    }
}
impl PrepareInput {
    fn apply_section_selection(&mut self) -> Result<(), ApiError> {
        let Some(sections) = &self.sections else {
            return Ok(());
        };
        if sections.len() > 11
            || sections
                .iter()
                .enumerate()
                .any(|(index, section)| sections[..index].contains(section))
        {
            return Err(err(
                StatusCode::BAD_REQUEST,
                "Vsak odsek poročila lahko izberete samo enkrat.",
            ));
        }
        if self.profile == ReportProfile::Lite
            && sections.iter().any(|section| section.requires_pro())
        {
            return Err(err(
                StatusCode::BAD_REQUEST,
                "Nekateri izbrani odseki so na voljo samo v poročilu Pro.",
            ));
        }
        if sections.contains(&ReportSection::Comparison) {
            if self.comparison_from.is_none() || self.comparison_to.is_none() {
                return Err(err(
                    StatusCode::BAD_REQUEST,
                    "Za izbrani odsek primerjave določite oba datuma.",
                ));
            }
        } else {
            self.comparison_from = None;
            self.comparison_to = None;
        }
        if sections.contains(&ReportSection::SeasonComparison) {
            if self.season_comparison.is_none() {
                return Err(err(
                    StatusCode::BAD_REQUEST,
                    "Za primerjavo po letih izberite letni čas in obe leti.",
                ));
            }
        } else {
            self.season_comparison = None;
        }
        if sections.contains(&ReportSection::Finance) {
            if self.finance.is_none() {
                return Err(err(
                    StatusCode::BAD_REQUEST,
                    "Za izbrani finančni odsek potrdite cenik za isto obdobje.",
                ));
            }
        } else {
            self.finance = None;
        }
        Ok(())
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SeasonComparison {
    kind: String,
    current_year: i32,
    previous_year: i32,
}
fn season_range(year: i32, kind: &str) -> Option<(String, String)> {
    if !(1001..=9999).contains(&year) {
        return None;
    }
    let (from, to) = match kind {
        "winter" => (
            format!("{}-12-01", year - 1),
            format!(
                "{year}-02-{}",
                if chrono::NaiveDate::from_ymd_opt(year, 2, 29).is_some() {
                    29
                } else {
                    28
                }
            ),
        ),
        "spring" => (format!("{year}-03-01"), format!("{year}-05-31")),
        "summer" => (format!("{year}-06-01"), format!("{year}-08-31")),
        "autumn" => (format!("{year}-09-01"), format!("{year}-11-30")),
        _ => return None,
    };
    Some((from, to))
}
fn query<T: DeserializeOwned>(value: Value) -> Result<Query<T>, ApiError> {
    serde_json::from_value(value).map(Query).map_err(|_| {
        err(
            StatusCode::BAD_REQUEST,
            "Nastavitve poročila niso veljavne.",
        )
    })
}
fn value<T: Serialize>(value: Json<T>) -> Result<Value, ApiError> {
    serde_json::to_value(value.0).map_err(|_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Poročila ni mogoče pripraviti.",
        )
    })
}
pub async fn prepare(
    State(pool): State<PgPool>,
    Extension(key): Extension<SigningKey>,
    Extension(viewer): Extension<Viewer>,
    Path(id): Path<String>,
    Json(mut input): Json<PrepareInput>,
) -> Result<Json<SignedReport>, ApiError> {
    input.apply_section_selection()?;
    let _permit = PREPARING.try_acquire().map_err(|_| {
        err(
            StatusCode::TOO_MANY_REQUESTS,
            "Drugo poročilo se še pripravlja. Poskusite znova čez trenutek.",
        )
    })?;
    measurements::parse_meter_id(&id)?;
    periods::date_range(&input.from, &input.to).map_err(|_| {
        err(
            StatusCode::BAD_REQUEST,
            "Izberite veljavno obdobje do 1096 dni.",
        )
    })?;
    if input.detail_date < input.from
        || input.detail_date > input.to
        || periods::parse_date(&input.detail_date).is_err()
        || input.start_hour > 23
        || input.end_hour > 23
        || input.start_hour == input.end_hour
        || input.threshold_kw.len() > 43
        || !input
            .threshold_kw
            .chars()
            .all(|c| c.is_ascii_digit() || c == '.')
        || input
            .threshold_kw
            .parse::<bigdecimal::BigDecimal>()
            .is_err()
    {
        return Err(err(
            StatusCode::BAD_REQUEST,
            "Preverite dan za urni pregled, izbrane nočne ure in prag moči.",
        ));
    }
    if input.profile == ReportProfile::Lite
        && (input.finance.is_some()
            || input.comparison_from.is_some()
            || input.comparison_to.is_some()
            || input.season_comparison.is_some())
    {
        return Err(err(
            StatusCode::BAD_REQUEST,
            "Finančni pregled in primerjava obdobij sodita v poročilo Pro.",
        ));
    }
    if input
        .finance
        .as_ref()
        .is_some_and(|f| f["from"] != input.from || f["to"] != input.to)
    {
        return Err(err(
            StatusCode::BAD_REQUEST,
            "Potrjeni cenik mora veljati za isti izbor kot poročilo.",
        ));
    }
    let analysis = periods::date_range(&input.analysis_from, &input.analysis_to).map_err(|_| {
        err(
            StatusCode::BAD_REQUEST,
            "Preverite obdobje podrobnih analiz.",
        )
    })?;
    if input.analysis_from < input.from
        || input.analysis_to > input.to
        || (analysis.end - analysis.start).num_hours() > 25 * 31
        || input.detail_date < input.analysis_from
        || input.detail_date > input.analysis_to
        || (periods::parse_date(&input.analysis_to).unwrap()
            - periods::parse_date(&input.analysis_from).unwrap())
        .num_days()
            >= 31
    {
        return Err(err(
            StatusCode::BAD_REQUEST,
            "Podrobne analize naj zajemajo največ 31 dni znotraj poročila.",
        ));
    }
    if input.comparison_from.is_some() != input.comparison_to.is_some() {
        return Err(err(
            StatusCode::BAD_REQUEST,
            "Primerjava potrebuje oba datuma.",
        ));
    }
    if let (Some(a), Some(b)) = (&input.comparison_from, &input.comparison_to) {
        periods::date_range(a, b)
            .map_err(|_| err(StatusCode::BAD_REQUEST, "Primerjalno obdobje ni veljavno."))?;
    }
    analytics::parse_threshold(&input.threshold_kw)?;
    if let Some(f) = &input.finance {
        let input: finance_report::ReportInput = serde_json::from_value(f.clone())
            .map_err(|_| err(StatusCode::BAD_REQUEST, "Cenik ni veljaven."))?;
        finance_report::plan(&input).map_err(|_| {
            err(
                StatusCode::BAD_REQUEST,
                "Cenik potrebuje potrjen model, cene in celotno obdobje.",
            )
        })?;
    }
    if let Some(s) = &input.season_comparison
        && (s.current_year == s.previous_year
            || season_range(s.current_year, &s.kind).is_none()
            || season_range(s.previous_year, &s.kind).is_none())
    {
        return Err(err(
            StatusCode::BAD_REQUEST,
            "Preverite leti in koledarski letni čas.",
        ));
    }
    let isolated = PgPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(std::time::Duration::from_secs(5))
        .max_lifetime(None)
        .idle_timeout(None)
        .connect_with(pool.connect_options().as_ref().clone())
        .await
        .map_err(|_| {
            err(
                StatusCode::SERVICE_UNAVAILABLE,
                "Povezave za poročilo ni mogoče pripraviti.",
            )
        })?;
    let result = tokio::time::timeout(std::time::Duration::from_secs(110), async {
        sqlx::query("SET TIME ZONE 'UTC'")
            .execute(&isolated)
            .await
            .map_err(|_| {
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Časovnega pasu ni mogoče nastaviti.",
                )
            })?;
        let session: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
            .fetch_one(&isolated)
            .await
            .map_err(|_| {
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Posnetka ni mogoče pripraviti.",
                )
            })?;
        sqlx::raw_sql("SET SESSION CHARACTERISTICS AS TRANSACTION ISOLATION LEVEL REPEATABLE READ")
            .execute(&isolated)
            .await
            .map_err(|_| {
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Časovnega posnetka ni mogoče pripraviti.",
                )
            })?;
        sqlx::raw_sql("START TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&isolated)
            .await
            .map_err(|_| {
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Časovnega posnetka ni mogoče pripraviti.",
                )
            })?;
        let prepared = build(isolated.clone(), key, id, input, session).await?;
        persist(&pool, viewer.user_id.as_deref(), prepared).await
    })
    .await;
    let _ = sqlx::raw_sql("ROLLBACK").execute(&isolated).await;
    isolated.close().await;
    result.map_err(|_| {
        err(
            StatusCode::GATEWAY_TIMEOUT,
            "Priprava poročila je trajala predolgo. Izberite krajše obdobje.",
        )
    })?
}
async fn build(
    pool: PgPool,
    key: SigningKey,
    id: String,
    input: PrepareInput,
    session: i32,
) -> Result<PreparedSnapshot, ApiError> {
    macro_rules! read {
        ($method:ident,$q:expr) => {
            value(analytics::$method(State(pool.clone()), Path(id.clone()), Ok(query($q)?)).await?)?
        };
    }
    let meter_id = measurements::parse_meter_id(&id)?;
    macro_rules! read_core {
        ($method:ident,$q:expr) => {
            value(analytics::$method(&pool, meter_id, query($q)?.0).await?)?
        };
    }
    macro_rules! read_in_snapshot {
        ($method:ident,$input:expr) => {{
            let mut connection = pool.acquire().await.map_err(|_| {
                err(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "Posnetka meritev ni mogoče prebrati.",
                )
            })?;
            value(analytics::$method(&mut connection, meter_id, $input).await?)?
        }};
    }
    let Json(mut snapshot) = report_api::report(
        State(pool.clone()),
        Extension(key.clone()),
        Path(id.clone()),
        Ok(query(
            json!({"from":input.from,"to":input.to,"grouping":input.grouping}),
        )?),
    )
    .await?;
    let pro = input.profile == ReportProfile::Pro;
    let selected = |section| {
        input
            .sections
            .as_ref()
            .is_none_or(|sections| sections.contains(&section))
    };
    let days = (periods::parse_date(&input.to).unwrap()
        - periods::parse_date(&input.from).unwrap())
    .num_days()
        + 1;
    let mut settings = vec![format!("Obdobje: {} do {}", input.from, input.to)];
    if selected(ReportSection::Night)
        || selected(ReportSection::Patterns)
        || selected(ReportSection::Insights)
        || (pro && selected(ReportSection::Heatmap))
    {
        settings.push(format!(
            "Podrobne analize: {} do {}",
            input.analysis_from, input.analysis_to
        ));
    }
    if selected(ReportSection::Night) || selected(ReportSection::Insights) {
        settings.push(format!(
            "Nočno okno: {:02}:00-{:02}:00",
            input.start_hour, input.end_hour
        ));
    }
    if selected(ReportSection::Duration) || selected(ReportSection::Insights) {
        settings.push(format!(
            "Analitični prag: {} kW (ni dogovorjena moč)",
            input.threshold_kw
        ));
    }
    if selected(ReportSection::Patterns) {
        settings.push(format!("Podrobni urni dan: {}", input.detail_date));
    }
    let mut sections = vec![];
    if days == 1 {
        let daily = value(
            measurements::list_measurements(
                State(pool.clone()),
                Path(id.clone()),
                Ok(query(json!({"date":input.from}))?),
            )
            .await?,
        )?;
        sections.push(b::daily(&daily, pro));
    } else {
        let resolution = if days <= 800 { "day" } else { "month" };
        let overview = read!(
            analytics,
            json!({"from":input.from,"to":input.to,"resolution":resolution})
        );
        sections.push(b::overview(&overview, pro));
    }
    if selected(ReportSection::Quality) {
        let quality = read_core!(read_quality, json!({"from":input.from,"to":input.to}));
        sections.push(b::quality(&quality, pro));
    }
    if selected(ReportSection::Night) {
        let night = read_core!(
            read_night,
            json!({"from":input.analysis_from,"to":input.analysis_to,"startHour":input.start_hour,"endHour":input.end_hour})
        );
        let mut night_section = b::night(&night);
        night_section.notes.insert(
            0,
            format!(
                "Nočni pregled zajema obdobje od {} do {}.",
                input.analysis_from, input.analysis_to
            ),
        );
        sections.push(night_section);
    }
    let descriptions = if selected(ReportSection::Insights) {
        Some(
            serde_json::from_str(include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/assets/report-insights.sl.json"
            )))
            .map_err(|_| {
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Opisov ugotovitev ni mogoče prebrati.",
                )
            })?,
        )
    } else {
        None
    };
    let mut first = periods::parse_date(&input.analysis_from).unwrap();
    let last = periods::parse_date(&input.analysis_to).unwrap();
    while (selected(ReportSection::Patterns)
        || descriptions.is_some()
        || (pro && selected(ReportSection::Heatmap)))
        && first <= last
    {
        let end = (first + Duration::days(30)).min(last);
        let from = first.to_string();
        let to = end.to_string();
        let scope = format!("{from} do {to}");
        if selected(ReportSection::Patterns) {
            let patterns = read!(patterns, json!({"from":from,"to":to}));
            sections.push(b::patterns(&patterns, &scope, &input.detail_date));
        }
        if let Some(descriptions) = &descriptions {
            let findings = read!(
                insights,
                json!({"from":from,"to":to,"thresholdKw":input.threshold_kw,"startHour":input.start_hour,"endHour":input.end_hour})
            );
            sections.push(b::insights(&findings, &scope, descriptions));
        }
        if pro && selected(ReportSection::Heatmap) {
            let hourly = read!(analytics, json!({"from":from,"to":to,"resolution":"hour"}));
            let mut section = Section::new(&format!("Toplotni zemljevid: {scope}"));
            section.notes.push("Vsako polje predstavlja eno uro meritev v UTC. Jeseni je polje za ponovljeno lokalno uro razdeljeno na dve polovici. Prazno polje pomeni, da ni uporabne meritve, pika pa označuje nepopolne podatke.".into());
            for (i, name) in [(0, "Prevzem"), (1, "Oddaja")] {
                let mut heat = vec![];
                for bucket in b::array(&hourly, "/buckets") {
                    let start = DateTime::parse_from_rfc3339(&b::label(bucket, "/startUtc"))
                        .map_err(|_| {
                            err(
                                StatusCode::INTERNAL_SERVER_ERROR,
                                "Časovni podatki poročila niso veljavni.",
                            )
                        })?
                        .with_timezone(&Ljubljana);
                    heat.push(HeatCell {
                        date: start.date_naive().to_string(),
                        hour: start.hour(),
                        end_utc: b::label(bucket, "/endUtc"),
                        value: b::text(
                            bucket,
                            &format!("/series/{i}/analysis/available/energyKwh"),
                        ),
                        complete: bucket["series"][i]["analysis"]["coverage"]["status"]
                            == "complete",
                    });
                }
                section.charts.push(Plot {
                    title: format!("{name}: energija po urah"),
                    unit: "kWh/uro".into(),
                    kind: "heatmap".into(),
                    labels: vec![],
                    series: vec![],
                    heat,
                });
            }
            sections.push(section);
        }
        first = end + Duration::days(1);
    }
    if selected(ReportSection::Duration) {
        let duration = read_core!(
            read_duration,
            json!({"from":input.from,"to":input.to,"thresholdKw":input.threshold_kw})
        );
        sections.push(b::duration(&duration, pro));
    }
    if pro {
        if selected(ReportSection::Profile) {
            let profile = read_core!(read_profile, json!({"from":input.from,"to":input.to}));
            sections.push(b::profile(&profile));
        }
        if selected(ReportSection::Seasons) {
            let seasons = read_in_snapshot!(
                read_seasons,
                query(json!({"from":input.from,"to":input.to}))?.0
            );
            sections.push(b::seasons(&seasons));
        }
        if let (Some(comparison_from), Some(comparison_to)) =
            (input.comparison_from, input.comparison_to)
        {
            let comparison = read_in_snapshot!(
                read_comparison,
                query(json!({"from":input.from,"to":input.to,"previousFrom":comparison_from,"previousTo":comparison_to}))?.0
            );
            sections.push(b::comparison(&comparison));
            settings.push(format!(
                "Primerjalno obdobje: {comparison_from} do {comparison_to}"
            ));
        }
        if let Some(s) = input.season_comparison {
            let (a, b) = season_range(s.current_year, &s.kind).unwrap();
            let (c, d) = season_range(s.previous_year, &s.kind).unwrap();
            let current = read_in_snapshot!(read_seasons, query(json!({"from":a,"to":b}))?.0);
            let previous = read_in_snapshot!(read_seasons, query(json!({"from":c,"to":d}))?.0);
            sections.push(b::season_comparison(
                &current,
                &previous,
                s.current_year,
                s.previous_year,
                &s.kind,
            ));
            settings.push(format!(
                "Isti letni čas med leti: {} / {} ({})",
                s.current_year, s.previous_year, s.kind
            ));
        }
        if selected(ReportSection::Finance) {
            let finance = if let Some(f) = input.finance {
                let payload = serde_json::from_value(f)
                    .map_err(|_| err(StatusCode::BAD_REQUEST, "Finančni podatki niso veljavni."))?;
                Some(read_in_snapshot!(read_finance_report, payload))
            } else {
                None
            };
            sections.push(b::finance(finance.as_ref()));
        }
    }
    let final_session: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&pool)
        .await
        .map_err(|_| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Posnetka ni mogoče potrditi.",
            )
        })?;
    if final_session != session {
        return Err(err(
            StatusCode::SERVICE_UNAVAILABLE,
            "Povezava med pripravo poročila se je spremenila. Pripravite ga znova.",
        ));
    }
    let bundle = Bundle {
        created_at: Utc::now().to_rfc3339_opts(SecondsFormat::Nanos, true),
        profile: input.profile,
        settings: settings.clone(),
        sections,
    };
    let bytes = serde_json::to_vec(&bundle).map_err(|_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Posnetka poročila ni mogoče pripraviti.",
        )
    })?;
    if bytes.len() > MAX_SNAPSHOT_BYTES {
        return Err(err(
            StatusCode::PAYLOAD_TOO_LARGE,
            "Poročilo je preobsežno. Izberite krajše obdobje.",
        ));
    }
    let token = key.sign_report(&bytes);
    let now = Utc::now().with_nanosecond(0).expect("valid timestamp");
    let expires_at = now + Duration::minutes(30);
    snapshot.report.generated_at_utc = now.to_rfc3339_opts(SecondsFormat::Secs, true);
    snapshot.report.expires_at_utc = expires_at.to_rfc3339_opts(SecondsFormat::Secs, true);
    snapshot.report.edition = Some(ReportEdition {
        profile: input.profile,
        bundle_id: token,
        analysis_from: input.analysis_from,
        analysis_to: input.analysis_to,
        detail_date: input.detail_date,
        settings,
        sections: bundle
            .sections
            .iter()
            .map(|s| SectionOverview {
                title: s.title.clone(),
                charts: s.charts.len(),
                tables: s.tables.len(),
            })
            .collect(),
    });
    snapshot.signature = key.sign_report(&serde_json::to_vec(&snapshot.report).map_err(|_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Poročila ni mogoče podpisati.",
        )
    })?);
    Ok(PreparedSnapshot {
        snapshot,
        payload: bytes,
        expires_at: expires_at.naive_utc(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        Router,
        body::{Body, to_bytes},
        http::Request,
        middleware,
        routing::post,
    };
    use sqlx::{ConnectOptions, postgres::PgConnectOptions};
    use tower::ServiceExt;

    use crate::{infrastructure::migrations, measurement_api::access::authorize_meter};

    #[tokio::test]
    #[ignore = "requires an empty, isolated PostgreSQL database ending in _report_bundle_test"]
    async fn prepared_report_exports_across_connections_and_enforces_scope_and_expiry() {
        let url = std::env::var("BESOLAR_REPORT_BUNDLE_TEST_URL").unwrap();
        let options: PgConnectOptions = url.parse().unwrap();
        assert!(
            options
                .get_database()
                .unwrap()
                .ends_with("_report_bundle_test")
        );
        let options = options.disable_statement_logging();
        let pool = PgPool::connect_with(options.clone()).await.unwrap();
        let tables: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM information_schema.TABLES WHERE table_schema=current_schema()",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(tables, 0, "test database must be empty");
        migrations::run(&pool).await.unwrap();
        sqlx::raw_sql(
            "INSERT INTO users (id,created_at,updated_at) VALUES
                ('owner',(CURRENT_TIMESTAMP AT TIME ZONE 'UTC'),(CURRENT_TIMESTAMP AT TIME ZONE 'UTC')), ('other',(CURRENT_TIMESTAMP AT TIME ZONE 'UTC'),(CURRENT_TIMESTAMP AT TIME ZONE 'UTC'));
             INSERT INTO narocniki (id,naziv) VALUES (1,'Fixture');
             INSERT INTO merilna_mesta (id,usage_point,narocnik_id,naziv,owner_user_id) VALUES
                 (1,'owner-point',1,'Testno merilno mesto','owner'),
                 (2,'demo-point',1,'Vzorčno merilno mesto',NULL);",
        )
        .execute(&pool)
        .await
        .unwrap();
        crate::infrastructure::measurement_store::configure().unwrap();
        async fn write_fixture(pool: &PgPool, value: &str) {
            let mut tx = pool.begin().await.unwrap();
            crate::infrastructure::measurement_store::write(&mut tx,1,
                &[crate::moj_elektro::provider::Reading {
                    utc: "2026-11-27T00:15:00".parse().unwrap(),
                    register: measurements::IMPORT_ENERGY,
                    original: "2026-11-27T00:15:00Z".into(),
                    value: value.parse().unwrap(),
                    qualities: Vec::new(),
                }]).await.unwrap();
            tx.commit().await.unwrap();
        }
        write_fixture(&pool, "0.1234567890123456789").await;
        let key = SigningKey::from_hex(&"0b".repeat(32)).unwrap();
        let viewer = |user: &str| Viewer {
            user_id: Some(user.into()),
            demo_enabled: true,
        };
        let input = json!({"from":"2026-11-27","to":"2026-11-27","grouping":"month","profile":"lite","thresholdKw":"5","startHour":22,"endHour":6,"detailDate":"2026-11-27","analysisFrom":"2026-11-27","analysisTo":"2026-11-27"});
        let Json(prepared) = prepare(
            State(pool.clone()),
            Extension(key.clone()),
            Extension(viewer("owner")),
            Path("1".into()),
            Json(serde_json::from_value(input.clone()).unwrap()),
        )
        .await
        .unwrap_or_else(|error| panic!("prepare failed: {}", error.1.0.error));
        let mut custom_input = input;
        custom_input["sections"] = json!(["duration", "quality"]);
        let Json(custom) = prepare(
            State(pool.clone()),
            Extension(key.clone()),
            Extension(viewer("owner")),
            Path("1".into()),
            Json(serde_json::from_value(custom_input).unwrap()),
        )
        .await
        .unwrap_or_else(|error| panic!("custom prepare failed: {}", error.1.0.error));
        let edition = custom.report.edition.as_ref().unwrap();
        assert_eq!(
            edition
                .sections
                .iter()
                .map(|section| section.title.as_str())
                .collect::<Vec<_>>(),
            [
                "Izmenjava z omrežjem skozi dan",
                "Pokritost in kakovost",
                "Konice in trajanje obremenitve"
            ],
        );
        assert!(
            edition
                .settings
                .iter()
                .all(|setting| !setting.contains("Nočno okno"))
        );
        pool.close().await;

        let pool = PgPool::connect_with(options).await.unwrap();
        write_fixture(&pool, "42").await;
        let export = |user: &str, meter: i64, snapshot: &SignedReport| {
            let app = Router::new()
                .route(
                    "/api/meters/{id}/report-export",
                    post(report_api::export_report),
                )
                .route_layer(middleware::from_fn_with_state(
                    pool.clone(),
                    authorize_meter,
                ))
                .layer(Extension(viewer(user)))
                .layer(Extension(key.clone()))
                .with_state(pool.clone());
            app.oneshot(
                Request::post(format!("/api/meters/{meter}/report-export"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({"snapshot": snapshot, "format":"csv"}).to_string(),
                    ))
                    .unwrap(),
            )
        };
        let response = export("owner", 1, &prepared).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()["cache-control"], "no-store");
        let bytes = to_bytes(response.into_body(), MAX_SNAPSHOT_BYTES)
            .await
            .unwrap();
        let csv = std::str::from_utf8(&bytes).unwrap();
        assert!(csv.contains("Pokritost in kakovost"));
        assert!(csv.contains("0.1234567890123456789"));

        let response = export("owner", 1, &custom).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = to_bytes(response.into_body(), MAX_SNAPSHOT_BYTES)
            .await
            .unwrap();
        let csv = std::str::from_utf8(&bytes).unwrap();
        assert!(csv.contains("Pokritost in kakovost"));
        assert!(csv.contains("Konice in trajanje obremenitve"));
        assert!(!csv.contains("Nočno okno"));
        assert!(!csv.contains("Nočni odjem in osnovna obremenitev"));

        assert_eq!(
            export("other", 1, &prepared).await.unwrap().status(),
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            export("owner", 2, &prepared).await.unwrap().status(),
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            get(&pool, &key, Some("other"), &prepared.report)
                .await
                .err()
                .unwrap()
                .0,
            StatusCode::GONE
        );
        let mut tampered = prepared.clone();
        tampered.report.edition.as_mut().unwrap().profile = ReportProfile::Pro;
        assert_eq!(
            export("owner", 1, &tampered).await.unwrap().status(),
            StatusCode::FORBIDDEN
        );
        tampered.signature = key.sign_report(&serde_json::to_vec(&tampered.report).unwrap());
        assert_eq!(
            export("owner", 1, &tampered).await.unwrap().status(),
            StatusCode::GONE
        );

        sqlx::query(
            "UPDATE prepared_report_bundles SET expires_at=(CURRENT_TIMESTAMP AT TIME ZONE 'UTC')-INTERVAL '1 second'",
        )
        .execute(&pool)
        .await
        .unwrap();
        assert_eq!(
            export("owner", 1, &prepared).await.unwrap().status(),
            StatusCode::GONE
        );
        remove_expired(&mut pool.acquire().await.unwrap())
            .await
            .unwrap();
        let remaining: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM prepared_report_bundles")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(remaining, 0);
    }

    #[tokio::test]
    async fn invalid_report_settings_fail_before_opening_a_snapshot_connection() {
        let pool = PgPool::connect_lazy("postgres://test:test@127.0.0.1/test").unwrap();
        let base = json!({"from":"2026-11-27","to":"2026-11-27","grouping":"month","profile":"lite","thresholdKw":"5","startHour":22,"endHour":6,"detailDate":"2026-11-27","analysisFrom":"2026-11-27","analysisTo":"2026-11-27"});
        for (key, value) in [
            ("thresholdKw", json!("-1")),
            ("analysisFrom", json!("2026-11-26")),
            ("detailDate", json!("2026-11-28")),
            ("startHour", json!(6)),
            ("finance", json!({"from":"2026-11-27","to":"2026-11-27"})),
            ("comparisonFrom", json!("2026-11-26")),
            ("sections", json!(["quality", "quality"])),
            ("sections", json!(["finance"])),
            (
                "seasonComparison",
                json!({"kind":"winter","currentYear":2026,"previousYear":2025}),
            ),
        ] {
            let mut input = base.clone();
            input[key] = value;
            let result = prepare(
                State(pool.clone()),
                Extension(SigningKey::from_hex(&"0b".repeat(32)).unwrap()),
                Extension(Viewer {
                    user_id: None,
                    demo_enabled: true,
                }),
                Path("1".into()),
                Json(serde_json::from_value(input).unwrap()),
            )
            .await;
            assert_eq!(result.err().unwrap().0, StatusCode::BAD_REQUEST);
        }
        assert_eq!(pool.size(), 0);
    }
    #[test]
    fn explicit_sections_require_settings_for_pro_options() {
        let base = json!({"from":"2026-11-27","to":"2026-11-27","grouping":"month","profile":"pro","thresholdKw":"5","startHour":22,"endHour":6,"detailDate":"2026-11-27","analysisFrom":"2026-11-27","analysisTo":"2026-11-27"});
        for id in ["comparison", "seasonComparison", "finance"] {
            let mut input = base.clone();
            input["sections"] = json!([id]);
            let mut input: PrepareInput = serde_json::from_value(input).unwrap();
            assert_eq!(
                input.apply_section_selection().unwrap_err().0,
                StatusCode::BAD_REQUEST
            );
        }
        let mut unknown = base.clone();
        unknown["sections"] = json!(["unknown"]);
        assert!(serde_json::from_value::<PrepareInput>(unknown).is_err());
        let mut overview_only = base;
        overview_only["sections"] = json!([]);
        overview_only["finance"] = json!({"ignored":"unselected"});
        let mut input: PrepareInput = serde_json::from_value(overview_only).unwrap();
        assert!(input.apply_section_selection().is_ok());
        assert!(input.finance.is_none());
    }
    #[test]
    fn season_comparison_uses_calendar_bounds_and_leap_winters() {
        assert_eq!(
            season_range(2024, "winter"),
            Some(("2023-12-01".into(), "2024-02-29".into()))
        );
        assert_eq!(
            season_range(2026, "winter"),
            Some(("2025-12-01".into(), "2026-02-28".into()))
        );
        assert!(season_range(1000, "winter").is_none());
        assert!(season_range(2026, "fake").is_none());
    }
}
