//! SQL console: one statement on its own connection, in a background thread. Reads run
//! in a read-only transaction with a time limit; at most CONSOLE_ROW_LIMIT rows are
//! fetched, then the connection is dropped so the server stops sending.
use crate::*;
use futures_util::TryStreamExt;
use sqlx::{mysql::MySqlConnectOptions, Column, Connection, MySqlConnection, Row};
use std::{
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::Instant,
};

#[derive(Clone)]
pub struct ConsoleJob {
    pub statement: String,
    pub started: Instant,
    pub write: bool,
    state: Arc<Mutex<Option<std::result::Result<QueryResult, String>>>>,
    connection_id: Arc<AtomicU64>,
    options: Option<MySqlConnectOptions>,
}
impl ConsoleJob {
    pub fn result(&self) -> Option<std::result::Result<QueryResult, String>> {
        self.state.lock().ok().and_then(|s| s.clone())
    }
    pub fn running(&self) -> bool {
        self.state.lock().map(|s| s.is_none()).unwrap_or(false)
    }
    /// Cancel only the statement still running on the console connection.
    pub fn cancel(&self) {
        let id = self.connection_id.load(Ordering::Relaxed);
        let Some(options) = self.options.clone() else {
            return;
        };
        if id == 0 {
            return;
        }
        let active = Arc::clone(&self.connection_id);
        let sql = self.statement.clone();
        std::thread::spawn(move || {
            if let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                runtime.block_on(async move {
                    if let Ok(mut conn) = MySqlConnection::connect_with(&options).await {
                        // Resolving the current QUERY_ID avoids hitting a later
                        // statement if the target finishes during cancellation.
                        let query = sqlx::query_scalar::<_, u64>(
                            "SELECT CAST(QUERY_ID AS UNSIGNED) FROM information_schema.PROCESSLIST \
                             WHERE ID=? AND COMMAND IN ('Query','Execute') AND QUERY_ID<>0 \
                             AND (BINARY INFO=BINARY ? OR BINARY INFO=BINARY ?)",
                        )
                        .bind(id)
                        .bind(&sql)
                        .bind(timed_statement(&sql))
                        .fetch_optional(&mut conn)
                        .await;
                        if let Ok(Some(query_id)) = query {
                            if active.load(Ordering::Relaxed) == id {
                                let _ = sqlx::raw_sql(&format!("KILL QUERY ID {query_id}"))
                                    .execute(&mut conn)
                                    .await;
                            }
                        }
                    }
                });
            }
        });
    }
}
pub(crate) fn spawn(
    options: Option<MySqlConnectOptions>,
    database: String,
    statement: String,
    kind: ConsoleKind,
) -> ConsoleJob {
    let job = ConsoleJob {
        statement: statement.clone(),
        started: Instant::now(),
        write: kind == ConsoleKind::Write,
        state: Arc::new(Mutex::new(None)),
        connection_id: Arc::new(AtomicU64::new(0)),
        options: options.clone(),
    };
    let state = Arc::clone(&job.state);
    let connection_id = Arc::clone(&job.connection_id);
    std::thread::spawn(move || {
        let result = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(runtime) => {
                runtime.block_on(run(options, &database, &statement, kind, &connection_id))
            }
            Err(_) => Err(ConsoleError::Other(Error::Worker)),
        };
        connection_id.store(0, Ordering::Relaxed);
        if let Ok(mut slot) = state.lock() {
            *slot = Some(result.map_err(|e| e.to_string()));
        }
    });
    job
}
/// The user typed the statement: show the server's own message (it is about their SQL).
enum ConsoleError {
    Server(u16, String),
    Other(Error),
}
impl std::fmt::Display for ConsoleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Server(1317 | 1969, _) => {
                write!(f, "Dotaz byl zrušen nebo překročil časový limit {CONSOLE_SECONDS} s.")
            }
            Self::Server(1792, _) => write!(
                f,
                "Příkaz se pokusil zapisovat v režimu jen pro čtení (konzole čte v transakci READ ONLY)."
            ),
            Self::Server(code, message) => write!(f, "Chyba {code}: {}", safe_text(message)),
            Self::Other(error) => write!(f, "{error}"),
        }
    }
}
impl From<sqlx::Error> for ConsoleError {
    fn from(error: sqlx::Error) -> Self {
        if let sqlx::Error::Database(e) = &error {
            if let Some(mysql) = e.try_downcast_ref::<sqlx::mysql::MySqlDatabaseError>() {
                return Self::Server(mysql.number(), mysql.message().to_string());
            }
        }
        Self::Other(error.into())
    }
}
impl From<Error> for ConsoleError {
    fn from(error: Error) -> Self {
        Self::Other(error)
    }
}
fn timed_statement(statement: &str) -> String {
    let upper = statement.trim_start().to_ascii_uppercase();
    if upper.starts_with("SELECT") || upper.starts_with("WITH") {
        format!("SET STATEMENT max_statement_time={CONSOLE_SECONDS} FOR {statement}")
    } else {
        statement.to_string()
    }
}
async fn run(
    options: Option<MySqlConnectOptions>,
    database: &str,
    statement: &str,
    kind: ConsoleKind,
    connection_id: &AtomicU64,
) -> std::result::Result<QueryResult, ConsoleError> {
    let Some(options) = options else {
        return Ok(demo_result(statement));
    };
    let started = Instant::now();
    let mut conn = MySqlConnection::connect_with(&options)
        .await
        .map_err(|e| ConsoleError::Other(e.into()))?;
    let id: u64 = sqlx::query_scalar("SELECT CAST(CONNECTION_ID() AS UNSIGNED)")
        .fetch_one(&mut conn)
        .await?;
    connection_id.store(id, Ordering::Relaxed);
    if !database.is_empty() {
        sqlx::raw_sql(&format!("USE {}", backup::quote_ident(database)))
            .execute(&mut conn)
            .await?;
    }
    let mut result = QueryResult {
        statement: statement.to_string(),
        ..Default::default()
    };
    if kind == ConsoleKind::Write {
        // A standalone statement uses a fresh connection. Server defaults may
        // disable autocommit; closing it would silently roll back successful DML.
        // Never append COMMIT: a procedure may own its own transaction.
        sqlx::raw_sql("SET SESSION autocommit=1")
            .execute(&mut conn)
            .await?;
        let done = sqlx::raw_sql(statement).execute(&mut conn).await?;
        let open: u64 = sqlx::query_scalar("SELECT CAST(@@in_transaction AS UNSIGNED)")
            .fetch_one(&mut conn)
            .await?;
        if open != 0 {
            sqlx::raw_sql("ROLLBACK").execute(&mut conn).await?;
            return Err(Error::Validation(
                "Příkaz nechal otevřenou transakci. Konzole ji vrátila zpět; každý příkaz má vlastní spojení.".into(),
            ).into());
        }
        result.affected = Some(done.rows_affected());
        result.elapsed_ms = started.elapsed().as_millis() as u64;
        return Ok(result);
    }
    // Reads cannot change anything: a read-only transaction rejects writes (also from
    // functions), and SELECTs get a server-side time limit.
    sqlx::raw_sql("START TRANSACTION READ ONLY")
        .execute(&mut conn)
        .await?;
    let text = timed_statement(statement);
    {
        let mut stream = sqlx::raw_sql(&text).fetch(&mut conn);
        while let Some(row) = stream.try_next().await? {
            if result.columns.is_empty() {
                result.columns = row.columns().iter().map(|c| c.name().to_string()).collect();
            }
            if result.rows.len() >= CONSOLE_ROW_LIMIT {
                result.truncated = true;
                break;
            }
            result.rows.push(
                (0..row.columns().len())
                    .map(|i| cell_text(&row, i))
                    .collect(),
            );
        }
    }
    result.elapsed_ms = started.elapsed().as_millis() as u64;
    if result.truncated {
        // Unread rows would otherwise be drained; closing the socket stops the server.
        drop(conn);
    } else {
        let _ = sqlx::raw_sql("ROLLBACK").execute(&mut conn).await;
        let _ = conn.close().await;
    }
    Ok(result)
}
/// Text protocol: every value arrives as text; binary data is shown as hex.
fn cell_text(row: &sqlx::mysql::MySqlRow, index: usize) -> Option<String> {
    if let Ok(value) = row.try_get_unchecked::<Option<String>, _>(index) {
        return value.map(|v| safe_text(&v));
    }
    row.try_get_unchecked::<Option<Vec<u8>>, _>(index)
        .ok()
        .flatten()
        .map(|bytes| {
            let shown: String = bytes.iter().take(64).map(|b| format!("{b:02X}")).collect();
            format!(
                "0x{shown}{}",
                if bytes.len() > 64 {
                    format!("… ({} B)", bytes.len())
                } else {
                    String::new()
                }
            )
        })
}
fn demo_result(statement: &str) -> QueryResult {
    QueryResult {
        statement: statement.to_string(),
        columns: vec!["id".into(), "customer".into(), "total".into()],
        rows: (1..=5)
            .map(|i| {
                vec![
                    Some(i.to_string()),
                    Some(format!("Zákazník {i} (demo)")),
                    if i == 3 {
                        None
                    } else {
                        Some(format!("{}.50", i * 100))
                    },
                ]
            })
            .collect(),
        truncated: false,
        affected: None,
        elapsed_ms: 3,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[tokio::test]
    #[ignore = "requires a guarded private HARBOR_AUTOCOMMIT_TEST_SOCKET with --autocommit=0"]
    async fn standalone_dml_persists_but_explicit_transactions_are_not_committed() -> Result<()> {
        let path = std::env::var("HARBOR_AUTOCOMMIT_TEST_SOCKET").unwrap();
        let profile = Profile {
            user: std::env::var("USER").unwrap(),
            transport: Transport::Unix { path },
            ..Default::default()
        };
        let options = crate::backend::connect_options(&profile, &Secret::default())?;
        let mut admin = MySqlConnection::connect_with(&options).await?;
        let guard: String = sqlx::query_scalar(
            "SELECT marker FROM harbor_test_guard.instance WHERE @@skip_networking=1 AND @@autocommit=0",
        ).fetch_one(&mut admin).await?;
        assert_eq!(guard, "isolated-harbor-integration");
        let db = new_profile_id();
        let quoted = identifier(&db)?;
        sqlx::raw_sql(&format!(
            "CREATE DATABASE {quoted}; USE {quoted}; CREATE TABLE t(id INT PRIMARY KEY) ENGINE=InnoDB"
        )).execute(&mut admin).await?;
        sqlx::raw_sql(
            "CREATE PROCEDURE open_trx() BEGIN START TRANSACTION; INSERT INTO t VALUES (2); END",
        )
        .execute(&mut admin)
        .await?;
        let id = AtomicU64::new(0);
        let write = |sql| run(Some(options.clone()), &db, sql, ConsoleKind::Write, &id);
        let inserted = write("INSERT INTO t VALUES (1)")
            .await
            .map_err(|e| Error::Job(e.to_string()))?;
        assert_eq!(inserted.affected, Some(1));
        assert!(write("CALL open_trx()").await.is_err());
        let ids: Vec<i32> = sqlx::query_scalar("SELECT id FROM t ORDER BY id")
            .fetch_all(&mut admin)
            .await?;
        assert_eq!(ids, [1]);
        sqlx::raw_sql(&format!("DROP DATABASE {quoted}"))
            .execute(&mut admin)
            .await?;

        let job = spawn(
            Some(options),
            String::new(),
            "SELECT SLEEP(10)".into(),
            ConsoleKind::Read,
        );
        let deadline = Instant::now() + Duration::from_secs(4);
        while job.running() && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(100)).await;
            job.cancel();
        }
        assert!(
            !job.running(),
            "cancellation should interrupt the observed query"
        );
        assert_eq!(job.connection_id.load(Ordering::Relaxed), 0);
        Ok(())
    }
}
