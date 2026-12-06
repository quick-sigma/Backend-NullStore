//! Estado compartido: pool de lectores y un escritor único sobre SQLite.
//!
//! El contrato de los tests fija la base en `DATABASE_URL` con la forma
//! `sqlite://<ruta>` justo antes de llamar a `app()`. Sin la variable se usa
//! una base en memoria (el endpoint `/health` no necesita persistencia).
//!
//! Las lecturas usan un pool de conexiones y, en archivo, WAL; las escrituras
//! se serializan en una sola conexión para conservar la atomicidad del dominio.

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use rusqlite::Connection;
use tokio::sync::Semaphore;

use crate::error::{AppError, AppResult};

const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// Estado que comparten todos los handlers.
#[derive(Clone)]
pub struct AppState {
    writer: Arc<Mutex<Connection>>,
    readers: Arc<Mutex<Vec<Connection>>>,
    read_capacity: usize,
    read_slots: Arc<Semaphore>,
    write_slots: Arc<Semaphore>,
    database_url: Option<Arc<str>>,
}

impl AppState {
    /// Estado de una sola conexión (compatibilidad; sin pool de lectura).
    pub fn new(connection: Connection) -> Self {
        Self {
            writer: Arc::new(Mutex::new(connection)),
            readers: Arc::new(Mutex::new(Vec::new())),
            read_capacity: 0,
            read_slots: Arc::new(Semaphore::new(0)),
            write_slots: Arc::new(Semaphore::new(1)),
            database_url: None,
        }
    }

    /// Abre el escritor y un pool de lectores; activa WAL si la base es en archivo.
    pub fn try_new() -> Result<Self, String> {
        let url = std::env::var("DATABASE_URL").ok();
        let writer = try_connect()?;
        let in_memory = url.as_deref().is_none_or(is_memory_url);
        let read_capacity = if in_memory { 0 } else { read_pool_size() };

        let mut readers = Vec::with_capacity(read_capacity);
        for _ in 0..read_capacity {
            readers.push(open_reader(url.as_deref())?);
        }

        Ok(Self {
            writer: Arc::new(Mutex::new(writer)),
            readers: Arc::new(Mutex::new(readers)),
            read_capacity,
            read_slots: Arc::new(Semaphore::new(read_capacity)),
            write_slots: Arc::new(Semaphore::new(1)),
            database_url: url.map(Arc::from),
        })
    }

    /// Ejecuta una lectura en una conexión del pool (o en el escritor si no hay pool).
    pub async fn run_read<T, F>(&self, work: F) -> AppResult<T>
    where
        F: FnOnce(&Connection) -> AppResult<T> + Send + 'static,
        T: Send + 'static,
    {
        if self.read_capacity == 0 {
            return self.run_write(move |connection| work(connection)).await;
        }

        let permit = Arc::clone(&self.read_slots)
            .acquire_owned()
            .await
            .map_err(|_| AppError::internal("el pool de lectura está cerrado"))?;
        let readers = Arc::clone(&self.readers);
        let database_url = self.database_url.clone();

        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let mut pool = readers
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let connection = match pool.pop() {
                Some(connection) => connection,
                None => open_reader(database_url.as_deref())
                    .map_err(|error| AppError::internal(&error))?,
            };
            drop(pool);

            let result = work(&connection);
            readers
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(connection);
            result
        })
        .await
        .map_err(join_error)?
    }

    /// Ejecuta una escritura en la conexión única (también sirve de fallback de lectura).
    pub async fn run_write<T, F>(&self, work: F) -> AppResult<T>
    where
        F: FnOnce(&mut Connection) -> AppResult<T> + Send + 'static,
        T: Send + 'static,
    {
        let permit = Arc::clone(&self.write_slots)
            .acquire_owned()
            .await
            .map_err(|_| AppError::internal("el escritor está cerrado"))?;
        let writer = Arc::clone(&self.writer);

        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let mut connection = writer
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            work(&mut connection)
        })
        .await
        .map_err(join_error)?
    }
}

fn join_error(error: tokio::task::JoinError) -> AppError {
    tracing::error!(%error, "la tarea de base de datos no terminó");
    AppError::internal("la tarea de base de datos no terminó")
}

fn read_pool_size() -> usize {
    std::thread::available_parallelism()
        .map(|parallelism| parallelism.get())
        .unwrap_or(4)
        .clamp(1, 16)
}

fn is_memory_url(url: &str) -> bool {
    matches!(url, "sqlite::memory:" | "sqlite://:memory:" | "sqlite://")
}

fn open_reader(url: Option<&str>) -> Result<Connection, String> {
    let connection = match url {
        Some(url) => open_from_url(url)?,
        None => Connection::open_in_memory()
            .map_err(|error| format!("abrir SQLite en memoria: {error}"))?,
    };
    configure(&connection)?;
    connection
        .pragma_update(None, "query_only", "ON")
        .map_err(|error| format!("activar query_only: {error}"))?;
    Ok(connection)
}

fn configure(connection: &Connection) -> Result<(), String> {
    connection
        .busy_timeout(BUSY_TIMEOUT)
        .map_err(|error| format!("configurar busy_timeout: {error}"))?;
    connection
        .pragma_update(None, "foreign_keys", "ON")
        .map_err(|error| format!("activar foreign_keys: {error}"))
}

/// Abre la base configurada. Es la variante compatible con el harness, que
/// llama a `app()` sin manejar errores; entra en pánico si la configuración
/// es inválida. `main` usa [`try_app`](crate::try_app) para reportar el error.
pub fn connect() -> Connection {
    try_connect().unwrap_or_else(|error| panic!("{error}"))
}

/// Abre el escritor, aplica PRAGMAs, migra el esquema y activa WAL en archivo.
pub fn try_connect() -> Result<Connection, String> {
    let url = std::env::var("DATABASE_URL").ok();
    let connection = match url.as_deref() {
        Some(url) => open_from_url(url)?,
        None => Connection::open_in_memory()
            .map_err(|error| format!("no se pudo abrir la base SQLite en memoria: {error}"))?,
    };

    configure(&connection)?;
    connection
        .execute_batch(MIGRATION)
        .map_err(|error| format!("aplicar el esquema idempotente: {error}"))?;
    if url.as_deref().is_some_and(|url| !is_memory_url(url)) {
        enable_wal(&connection)?;
    }

    Ok(connection)
}

fn enable_wal(connection: &Connection) -> Result<(), String> {
    let mode: String = connection
        .query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))
        .map_err(|error| format!("activar WAL: {error}"))?;
    if !mode.eq_ignore_ascii_case("wal") {
        tracing::warn!(%mode, "SQLite no aceptó WAL; se mantiene el modo actual");
    }
    Ok(())
}

fn open_from_url(url: &str) -> Result<Connection, String> {
    if let Some(path) = url.strip_prefix("sqlite://") {
        if path.is_empty() || path == ":memory:" {
            return Connection::open_in_memory()
                .map_err(|error| format!("abrir SQLite en memoria: {error}"));
        }
        Connection::open(path)
            .map_err(|error| format!("no se pudo abrir la base SQLite {path}: {error}"))
    } else if let Some(path) = url.strip_prefix("sqlite:") {
        if path == ":memory:" || path.is_empty() {
            Connection::open_in_memory()
                .map_err(|error| format!("abrir SQLite en memoria: {error}"))
        } else {
            Connection::open(path)
                .map_err(|error| format!("no se pudo abrir la base SQLite {path}: {error}"))
        }
    } else {
        Err(format!(
            "DATABASE_URL no soportada: se esperaba sqlite://<ruta> (llegó {url})"
        ))
    }
}

/// Esquema mínimo del contrato, equivalente a `test/schema/database.sql`.
const MIGRATION: &str = r#"
CREATE TABLE IF NOT EXISTS category (
  id        INTEGER PRIMARY KEY AUTOINCREMENT,
  parent_id INTEGER REFERENCES category(id),
  name      TEXT NOT NULL,
  slug      TEXT NOT NULL UNIQUE
);
CREATE INDEX IF NOT EXISTS idx_category_parent ON category(parent_id);

CREATE TABLE IF NOT EXISTS product (
  id             INTEGER PRIMARY KEY AUTOINCREMENT,
  name           TEXT NOT NULL,
  description_md TEXT NOT NULL DEFAULT '',
  sku            TEXT NOT NULL UNIQUE,
  barcode        TEXT NOT NULL,
  brand          TEXT NOT NULL,
  status         TEXT NOT NULL,
  category_id    INTEGER NOT NULL REFERENCES category(id),
  created_at     TEXT NOT NULL,
  updated_at     TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_product_category ON product(category_id);

CREATE TABLE IF NOT EXISTS product_image (
  id         INTEGER PRIMARY KEY AUTOINCREMENT,
  product_id INTEGER NOT NULL REFERENCES product(id),
  url        TEXT NOT NULL,
  alt        TEXT NOT NULL DEFAULT '',
  position   INTEGER NOT NULL,
  is_primary INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS idx_image_product ON product_image(product_id);

CREATE TABLE IF NOT EXISTS variant (
  id         INTEGER PRIMARY KEY AUTOINCREMENT,
  product_id INTEGER NOT NULL REFERENCES product(id),
  parent_id  INTEGER REFERENCES variant(id),
  sku        TEXT NOT NULL UNIQUE,
  barcode    TEXT NOT NULL,
  price_clp  INTEGER NOT NULL,
  attrs      TEXT NOT NULL DEFAULT '{}'
);
CREATE INDEX IF NOT EXISTS idx_variant_product ON variant(product_id);
CREATE INDEX IF NOT EXISTS idx_variant_parent ON variant(parent_id);

CREATE TABLE IF NOT EXISTS product_metric (
  product_id   INTEGER PRIMARY KEY REFERENCES product(id),
  views        INTEGER NOT NULL DEFAULT 0,
  add_to_cart  INTEGER NOT NULL DEFAULT 0,
  purchases    INTEGER NOT NULL DEFAULT 0,
  rating_avg   REAL NOT NULL DEFAULT 0,
  rating_count INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS exchange_rate (
  base        TEXT NOT NULL,
  quote       TEXT NOT NULL,
  rate        REAL NOT NULL,
  fetched_at  TEXT NOT NULL,
  valid_until TEXT NOT NULL,
  PRIMARY KEY (base, quote)
);
"#;
