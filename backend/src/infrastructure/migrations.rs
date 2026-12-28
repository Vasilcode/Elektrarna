use sqlx::{PgPool, migrate::Migrator};

static MIGRATOR: Migrator = sqlx::migrate!("./migrations");

pub async fn run(pool: &PgPool) -> Result<(), String> {
    MIGRATOR.run(pool).await.map_err(|error| {
        tracing::error!(%error, "PostgreSQL migration failed");
        "Migracija PostgreSQL ni uspela.".into()
    })
}
