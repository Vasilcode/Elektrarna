use axum::{
    Json,
    extract::{Extension, Path, Request, State},
    http::{StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use sqlx::PgPool;

use super::models::ErrorResponse;
use crate::authentication::auth::{SessionAuth, session_user};
use crate::infrastructure::measurement_store;

pub type ApiError = (StatusCode, Json<ErrorResponse>);

pub fn error(status: StatusCode, error: &'static str) -> ApiError {
    (status, Json(ErrorResponse { error }))
}

#[derive(Clone)]
pub struct Access {
    pub auth: SessionAuth,
    pub demo_enabled: bool,
}

#[derive(Clone)]
pub struct Viewer {
    pub user_id: Option<String>,
    pub demo_enabled: bool,
}

#[derive(Clone)]
pub struct MeasurementRevision(pub Option<Vec<u8>>);

impl Viewer {
    pub fn require_user(&self) -> Result<&str, ApiError> {
        self.user_id.as_deref().ok_or_else(|| {
            error(
                StatusCode::UNAUTHORIZED,
                "Za uvoz meritev se prijavite v svoj račun.",
            )
        })
    }
}

pub async fn identify(State(access): State<Access>, mut request: Request, next: Next) -> Response {
    let user_id = match request.headers().get(header::COOKIE) {
        Some(value) => match value.to_str() {
            Ok(cookies) => match session_user(&access.auth, cookies).await {
                Ok(user) => user,
                Err(_) => {
                    return error(
                        StatusCode::SERVICE_UNAVAILABLE,
                        "Seje trenutno ni mogoče preveriti.",
                    )
                    .into_response();
                }
            },
            Err(_) => None,
        },
        None => None,
    };
    request.extensions_mut().insert(Viewer {
        user_id,
        demo_enabled: access.demo_enabled,
    });
    next.run(request).await
}

pub async fn authorize_meter(
    State(pool): State<PgPool>,
    Extension(viewer): Extension<Viewer>,
    Path(id): Path<i64>,
    mut request: Request,
    next: Next,
) -> Response {
    let revision = sqlx::query_as::<_, (Option<sqlx::types::Uuid>, Vec<i64>)>(
        "SELECT measurements_revision, ARRAY(SELECT version FROM measurement_versions WHERE meter_id=merilna_mesta.id ORDER BY version) FROM merilna_mesta \
         WHERE id = $1 AND (owner_user_id = $2 OR ($3 AND owner_user_id IS NULL))",
    )
    .bind(id)
    .bind(viewer.user_id.as_deref())
    .bind(viewer.demo_enabled)
    .fetch_optional(&pool)
    .await;
    match revision {
        Ok(Some((revision, versions))) => {
            request.extensions_mut().insert(MeasurementRevision(
                revision.map(|value| value.as_bytes().to_vec()),
            ));
            measurement_store::with_snapshot(id, versions, next.run(request)).await
        }
        Ok(None) => {
            error(StatusCode::NOT_FOUND, "Merilnega mesta ni mogoče najti.").into_response()
        }
        Err(_) => error(
            StatusCode::SERVICE_UNAVAILABLE,
            "Dostopa do merilnega mesta trenutno ni mogoče preveriti.",
        )
        .into_response(),
    }
}
