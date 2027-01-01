use std::fmt::{Display, Formatter};
use std::path::{Path, PathBuf};
use std::{fs, io};

use configuration::configuration::DatabaseConfig;
use sqlx::postgres::PgConnectOptions;
use sqlx::{Connection, PgConnection};

use crate::repository::PgRepository;

const ADVISORY_LOCK_KEY: i64 = 0x7275_7374_5F72_6F00;
const MAINTENANCE_DB: &str = "postgres";

const UNDEFINED_DATABASE: &str = "3D000";
const DUPLICATE_DATABASE: &str = "42P04";
const UNIQUE_VIOLATION: &str = "23505";

// Own schema: pg.sql drops `ragnarok` and PostgreSQL 15+ restricts `public`.
const CREATE_TRACKING_TABLE: &str = "CREATE SCHEMA IF NOT EXISTS rust_ro_migrations;
CREATE TABLE IF NOT EXISTS rust_ro_migrations.applied (name text PRIMARY KEY, applied_at timestamptz NOT NULL DEFAULT now());";

#[derive(Debug)]
pub enum MigrationError {
    Database { context: String, source: sqlx::Error },
    Io { path: PathBuf, source: io::Error },
    Script { path: PathBuf, source: sqlx::Error },
    UnterminatedCopy { path: PathBuf, line: usize },
}

impl Display for MigrationError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            MigrationError::Database { context, source } => write!(f, "{context}: {source}"),
            MigrationError::Io { path, source } => write!(f, "cannot read {}: {source}", path.display()),
            MigrationError::Script { path, source } => write!(f, "{} failed: {source}", path.display()),
            MigrationError::UnterminatedCopy { path, line } => {
                write!(f, "{}: COPY block starting at line {line} has no terminator", path.display())
            }
        }
    }
}

impl std::error::Error for MigrationError {}

fn database_error(context: impl Into<String>) -> impl FnOnce(sqlx::Error) -> MigrationError {
    let context = context.into();
    move |source| MigrationError::Database { context, source }
}

pub async fn migrate(configuration: &DatabaseConfig, root: &str) -> Result<(), MigrationError> {
    let (options, _) = PgRepository::connect_options(configuration).map_err(database_error("invalid database configuration"))?;
    let mut connection = connect_or_create(options, configuration).await?;
    let mut transaction = connection.begin().await.map_err(database_error("cannot start transaction"))?;
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(ADVISORY_LOCK_KEY)
        .execute(&mut *transaction)
        .await
        .map_err(database_error("cannot take the migration lock"))?;
    sqlx::raw_sql(CREATE_TRACKING_TABLE)
        .execute(&mut *transaction)
        .await
        .map_err(database_error("cannot create the migration tracking table"))?;

    let fresh = sqlx::query_scalar::<_, bool>("SELECT NOT EXISTS (SELECT 1 FROM pg_namespace WHERE nspname = 'ragnarok')")
        .fetch_one(&mut *transaction)
        .await
        .map_err(database_error("cannot check for the ragnarok schema"))?;
    if fresh {
        info!("Empty database, loading schema");
        ensure_schema_role(&mut transaction).await?;
        run_script(&mut transaction, &file_paths::at(root, file_paths::db::PG_SCHEMA)).await?;
        // The dump empties search_path for the whole session.
        sqlx::raw_sql("RESET ALL")
            .execute(&mut *transaction)
            .await
            .map_err(database_error("cannot reset session settings"))?;
    }

    let applied = sqlx::query_scalar::<_, String>("SELECT name FROM rust_ro_migrations.applied")
        .fetch_all(&mut *transaction)
        .await
        .map_err(database_error("cannot list applied migrations"))?;
    for path in migration_files(&file_paths::at(root, file_paths::db::MIGRATIONS_DIR))? {
        let Some(name) = path.file_name().map(|name| name.to_string_lossy().into_owned()) else {
            continue;
        };
        if applied.contains(&name) {
            continue;
        }
        info!("Applying migration {name}");
        run_script(&mut transaction, &path).await?;
        sqlx::query("INSERT INTO rust_ro_migrations.applied (name) VALUES ($1)")
            .bind(&name)
            .execute(&mut *transaction)
            .await
            .map_err(database_error(format!("cannot record migration {name}")))?;
    }

    if fresh {
        run_script(&mut transaction, &file_paths::at(root, file_paths::db::TEST_ACCOUNT)).await?;
    }
    transaction.commit().await.map_err(database_error("cannot commit migrations"))?;
    connection
        .close()
        .await
        .map_err(database_error("cannot close the migration connection"))
}

async fn connect_or_create(options: PgConnectOptions, configuration: &DatabaseConfig) -> Result<PgConnection, MigrationError> {
    let target = format!("{}:{}/{}", configuration.host, configuration.port, configuration.db);
    let context = format!("cannot connect to database {target}");
    match PgConnection::connect_with(&options).await {
        Ok(connection) => return Ok(connection),
        Err(e) if has_sql_state(&e, &[UNDEFINED_DATABASE]) => {}
        Err(e) => return Err(database_error(context)(e)),
    }

    info!("Creating database {}", configuration.db);
    let mut maintenance = PgConnection::connect_with(&options.clone().database(MAINTENANCE_DB))
        .await
        .map_err(database_error(format!(
            "cannot connect to the {MAINTENANCE_DB} database to create {target}"
        )))?;
    let create = format!("CREATE DATABASE {}", quote_identifier(&configuration.db));
    match sqlx::raw_sql(&create).execute(&mut maintenance).await {
        Ok(_) => {}
        // Another server instance created it first.
        Err(e) if has_sql_state(&e, &[DUPLICATE_DATABASE, UNIQUE_VIOLATION]) => {}
        Err(e) => return Err(database_error(format!("cannot create database {target}"))(e)),
    }
    maintenance
        .close()
        .await
        .map_err(database_error("cannot close the maintenance connection"))?;
    PgConnection::connect_with(&options).await.map_err(database_error(context))
}

// The SQL files assign ownership to `ragnarok`, which a non-superuser can only do as a member of that role.
async fn ensure_schema_role(connection: &mut PgConnection) -> Result<(), MigrationError> {
    let exists = sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'ragnarok')")
        .fetch_one(&mut *connection)
        .await
        .map_err(database_error("cannot check for the ragnarok role"))?;
    if !exists {
        sqlx::raw_sql("CREATE ROLE ragnarok NOLOGIN")
            .execute(&mut *connection)
            .await
            .map_err(database_error("cannot create the ragnarok role"))?;
    }
    let member = sqlx::query_scalar::<_, bool>("SELECT pg_has_role(current_user, 'ragnarok', 'USAGE')")
        .fetch_one(&mut *connection)
        .await
        .map_err(database_error("cannot check membership of the ragnarok role"))?;
    if !member {
        sqlx::raw_sql("GRANT ragnarok TO CURRENT_USER")
            .execute(&mut *connection)
            .await
            .map_err(database_error("cannot grant the ragnarok role to the configured user"))?;
    }
    Ok(())
}

fn has_sql_state(error: &sqlx::Error, states: &[&str]) -> bool {
    error
        .as_database_error()
        .and_then(|e| e.code())
        .is_some_and(|code| states.contains(&code.as_ref()))
}

fn quote_identifier(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

fn migration_files(dir: &Path) -> Result<Vec<PathBuf>, MigrationError> {
    let io_error = |source| MigrationError::Io {
        path: dir.to_path_buf(),
        source,
    };
    let mut paths = Vec::new();
    for entry in fs::read_dir(dir).map_err(io_error)? {
        paths.push(entry.map_err(io_error)?.path());
    }
    Ok(order_migrations(paths))
}

fn order_migrations(mut paths: Vec<PathBuf>) -> Vec<PathBuf> {
    paths.retain(|path| path.extension().is_some_and(|extension| extension == "sql"));
    paths.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
    paths
}

async fn run_script(connection: &mut PgConnection, path: &Path) -> Result<(), MigrationError> {
    let script = fs::read_to_string(path).map_err(|source| MigrationError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    let segments = split_script(&script).map_err(|line| MigrationError::UnterminatedCopy {
        path: path.to_path_buf(),
        line,
    })?;
    let script_error = |source| MigrationError::Script {
        path: path.to_path_buf(),
        source,
    };
    for segment in segments {
        match segment {
            Segment::Sql(sql) => {
                sqlx::raw_sql(&sql).execute(&mut *connection).await.map_err(script_error)?;
            }
            Segment::Copy { statement, data } => {
                let mut copy = connection.copy_in_raw(&statement).await.map_err(script_error)?;
                copy.send(data.as_bytes()).await.map_err(script_error)?;
                copy.finish().await.map_err(script_error)?;
            }
        }
    }
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
enum Segment {
    Sql(String),
    Copy { statement: String, data: String },
}

// `COPY ... FROM stdin` is a psql feature that raw_sql cannot run. The error is the line of an unterminated COPY.
fn split_script(script: &str) -> Result<Vec<Segment>, usize> {
    let mut segments = Vec::new();
    let mut sql = String::new();
    let mut lines = script.lines().enumerate();
    while let Some((index, line)) = lines.next() {
        let statement = line.trim_end();
        if statement.starts_with("COPY ") && statement.ends_with(" FROM stdin;") {
            push_sql(&mut segments, &mut sql);
            let mut data = String::new();
            loop {
                let (_, row) = lines.next().ok_or(index + 1)?;
                if row == "\\." {
                    break;
                }
                data.push_str(row);
                data.push('\n');
            }
            segments.push(Segment::Copy {
                statement: statement.to_string(),
                data,
            });
        } else if !statement.eq_ignore_ascii_case("BEGIN;") && !statement.eq_ignore_ascii_case("COMMIT;") {
            // The runner owns the transaction, so the script must not open or commit one.
            sql.push_str(line);
            sql.push('\n');
        }
    }
    push_sql(&mut segments, &mut sql);
    Ok(segments)
}

fn push_sql(segments: &mut Vec<Segment>, sql: &mut String) {
    let sql = std::mem::take(sql);
    let has_statement = sql.lines().map(str::trim).any(|line| !line.is_empty() && !line.starts_with("--"));
    if has_statement {
        segments.push(Segment::Sql(sql));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REPO_ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/..");

    #[test]
    fn split_script_extracts_copy_block() {
        let script = "SELECT 1;\nCOPY s.t (a, b) FROM stdin;\n1\tx\n2\t\\N\n\\.\nSELECT 2;\n";

        let segments = split_script(script).unwrap();

        assert_eq!(
            segments,
            vec![
                Segment::Sql("SELECT 1;\n".to_string()),
                Segment::Copy {
                    statement: "COPY s.t (a, b) FROM stdin;".to_string(),
                    data: "1\tx\n2\t\\N\n".to_string(),
                },
                Segment::Sql("SELECT 2;\n".to_string()),
            ]
        );
    }

    #[test]
    fn split_script_handles_crlf() {
        let script = "SELECT 1;\r\nCOPY s.t (a) FROM stdin;\r\n1\r\n\\.\r\n";

        let segments = split_script(script).unwrap();

        assert_eq!(
            segments,
            vec![
                Segment::Sql("SELECT 1;\n".to_string()),
                Segment::Copy {
                    statement: "COPY s.t (a) FROM stdin;".to_string(),
                    data: "1\n".to_string(),
                },
            ]
        );
    }

    #[test]
    fn split_script_skips_transaction_control_and_comment_only_segments() {
        let script = "-- header\r\nBEGIN;\r\nSELECT 1;\r\nCOMMIT;";

        let segments = split_script(script).unwrap();

        assert_eq!(segments, vec![Segment::Sql("-- header\nSELECT 1;\n".to_string())]);
        assert_eq!(split_script("BEGIN;\n\n-- nothing\nCOMMIT;\n").unwrap(), vec![]);
        assert_eq!(split_script("").unwrap(), vec![]);
    }

    #[test]
    fn split_script_rejects_unterminated_copy() {
        let script = "SELECT 1;\nCOPY s.t (a) FROM stdin;\n1\n";

        assert_eq!(split_script(script), Err(2));
    }

    #[test]
    fn split_script_leaves_no_copy_in_sql_segments_of_the_schema() {
        let script = fs::read_to_string(file_paths::at(REPO_ROOT, file_paths::db::PG_SCHEMA)).unwrap();
        let copy_statements = script.lines().filter(|line| line.starts_with("COPY ")).count();

        let segments = split_script(&script).unwrap();

        let mut copies = 0;
        for segment in segments {
            match segment {
                Segment::Sql(sql) => {
                    let leftover = sql.lines().find(|line| line.starts_with("COPY ") || *line == "\\.");
                    assert_eq!(leftover, None);
                }
                Segment::Copy { .. } => copies += 1,
            }
        }
        assert!(copy_statements > 0);
        assert_eq!(copies, copy_statements);
    }

    #[test]
    fn order_migrations_sorts_by_file_name_and_keeps_only_sql() {
        let paths = ["b/0002_b.sql", "a/0010_c.sql", "c/0001_a.sql", "a/notes.txt"]
            .map(PathBuf::from)
            .to_vec();

        let ordered = order_migrations(paths);

        assert_eq!(ordered, ["c/0001_a.sql", "b/0002_b.sql", "a/0010_c.sql"].map(PathBuf::from));
    }

    #[test]
    fn migration_files_lists_the_repository_migrations_in_order() {
        let files = migration_files(&file_paths::at(REPO_ROOT, file_paths::db::MIGRATIONS_DIR)).unwrap();

        let prefixes: Vec<String> = files
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().chars().take(4).collect())
            .collect();
        assert_eq!(prefixes[..4], ["0001", "0002", "0003", "0004"]);
    }

    #[test]
    fn migration_files_error_names_the_directory() {
        let error = migration_files(Path::new("missing_migrations_dir")).unwrap_err();

        assert!(error.to_string().contains("missing_migrations_dir"), "{error}");
    }

    #[test]
    fn quote_identifier_escapes_quotes() {
        assert_eq!(quote_identifier("ragnarok"), "\"ragnarok\"");
        assert_eq!(quote_identifier("a\"; drop"), "\"a\"\"; drop\"");
    }
}
