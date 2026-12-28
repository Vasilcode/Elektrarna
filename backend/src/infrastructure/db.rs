use std::time::Duration;

use super::config::Config;
use sqlx::{ConnectOptions, PgPool, postgres::PgPoolOptions};

pub async fn connect(config: &Config) -> Result<PgPool, sqlx::Error> {
    let options = config.database_options.clone().disable_statement_logging();

    PgPoolOptions::new()
        .max_connections(config.db_max_connections)
        .acquire_timeout(Duration::from_secs(config.db_acquire_timeout_secs))
        .after_connect(|connection, _| {
            Box::pin(async move {
                sqlx::query("SET TIME ZONE 'UTC'")
                    .execute(connection)
                    .await?;
                Ok(())
            })
        })
        .connect_with(options)
        .await
}
