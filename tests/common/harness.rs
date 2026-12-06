//! Infraestructura de los tests de integración: base SQLite temporal, router y
//! cliente HTTP en proceso.
//!
//! Contrato con la aplicación bajo test:
//!
//! * \`backend::app()\` resuelve su conexión desde la variable de entorno
//!   \`DATABASE_URL\`, con la forma \`sqlite://<ruta-absoluta>\` (convención SQLx).
//! * \`app()\` la lee al construir el router; el harness la fija justo antes.
//! * El harness crea el esquema fixture (\`test/schema/database.sql\`) y siembra
//!   con SQL directo, nunca a través de la API. La app debe tolerar un esquema
//!   ya existente (migraciones \`IF NOT EXISTS\` o sin migrar al arrancar).
//!
//! Como \`DATABASE_URL\` es estado global del proceso, todos los casos toman un
//! mutex de proceso mientras viven: un caso a la vez, cada uno con su archivo.
//! Así no hay fugas entre casos ni carreras de entorno.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, LazyLock,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use axum::{
    Router,
    body::Body,
    http::{
        Method, Request,
        header::{HeaderName, HeaderValue},
    },
};
use http_body_util::BodyExt;
use rusqlite::{Connection, types::ValueRef};
use serde_json::Value;
use tower::ServiceExt;

use crate::common::golden::RequestSpec;

/// Variable de entorno que la aplicación usa para localizar su base de datos.
pub const DB_ENV: &str = "DATABASE_URL";

/// Tablas del esquema fixture que un caso puede contar o inspeccionar.
pub const TABLES: [&str; 6] = [
    "category",
    "product",
    "product_image",
    "variant",
    "product_metric",
    "exchange_rate",
];

static ENV_GUARD: LazyLock<Arc<tokio::sync::Mutex<()>>> =
    LazyLock::new(|| Arc::new(tokio::sync::Mutex::new(())));
static SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// Directorio temporal propio de un caso. Se borra al terminar.
pub struct TempDb {
    dir: PathBuf,
    path: PathBuf,
}

impl TempDb {
    /// Crea el directorio, el archivo SQLite y aplica el esquema fixture.
    pub fn create(label: &str) -> Self {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default();
        let seq = SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join("nullstore-golden").join(format!(
            "{}-{stamp}-{seq}-{}",
            std::process::id(),
            sanitize(label)
        ));
        fs::create_dir_all(&dir)
            .unwrap_or_else(|e| panic!("no se pudo crear {}: {e}", dir.display()));
        let db = Self {
            path: dir.join("tienda.sqlite"),
            dir,
        };
        db.apply_schema();
        db
    }

    fn apply_schema(&self) {
        let schema = Path::new(env!("CARGO_MANIFEST_DIR")).join("test/schema/database.sql");
        let sql = fs::read_to_string(&schema)
            .unwrap_or_else(|e| panic!("no se pudo leer {}: {e}", schema.display()));
        self.connect()
            .execute_batch(&sql)
            .expect("el esquema fixture debe aplicarse sin errores");
    }

    /// Abre una conexión nueva (las conexiones no son \`Send\`: no se guardan).
    pub fn connect(&self) -> Connection {
        let conn = Connection::open(&self.path)
            .unwrap_or_else(|e| panic!("no se pudo abrir {}: {e}", self.path.display()));
        conn.busy_timeout(Duration::from_secs(5))
            .expect("busy_timeout");
        conn.pragma_update(None, "foreign_keys", "ON")
            .expect("foreign_keys");
        conn
    }

    /// URL que se publica en \`DATABASE_URL\`.
    pub fn url(&self) -> String {
        format!("sqlite://{}", self.path.display())
    }

    pub fn table_count(&self, table: &str) -> i64 {
        assert!(
            TABLES.contains(&table),
            "tabla desconocida {table}; usa una de {TABLES:?}"
        );
        self.connect()
            .query_row(&format!("SELECT COUNT(*) FROM \"{table}\""), [], |row| {
                row.get(0)
            })
            .unwrap_or_else(|e| panic!("contar {table}: {e}"))
    }

    /// Filas completas de una tabla, ordenadas por \`rowid\`.
    pub fn table_rows(&self, table: &str) -> Vec<BTreeMap<String, Value>> {
        assert!(
            TABLES.contains(&table),
            "tabla desconocida {table}; usa una de {TABLES:?}"
        );
        let conn = self.connect();
        let mut stmt = conn
            .prepare(&format!("SELECT * FROM \"{table}\" ORDER BY rowid"))
            .unwrap_or_else(|e| panic!("preparar {table}: {e}"));
        let names: Vec<String> = stmt.column_names().map(str::to_owned).collect();
        let rows = stmt
            .query_map([], |row| {
                let mut map = BTreeMap::new();
                for (index, name) in names.iter().enumerate() {
                    map.insert(name.clone(), json_value(row.get_ref(index)?));
                }
                Ok(map)
            })
            .unwrap_or_else(|e| panic!("leer {table}: {e}"));
        rows.collect::<Result<Vec<_>, _>>()
            .unwrap_or_else(|e| panic!("leer filas de {table}: {e}"))
    }

    /// Conteo de todas las tablas, para el reporte de la corrida.
    pub fn snapshot(&self) -> BTreeMap<String, i64> {
        TABLES
            .iter()
            .map(|table| ((*table).to_owned(), self.table_count(table)))
            .collect()
    }
}

impl Drop for TempDb {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn json_value(value: ValueRef<'_>) -> Value {
    match value {
        ValueRef::Integer(i) => Value::from(i),
        ValueRef::Real(f) => serde_json::Number::from_f64(f).map_or(Value::Null, Value::Number),
        ValueRef::Text(t) => Value::String(String::from_utf8_lossy(t).into_owned()),
        ValueRef::Blob(b) => Value::String(format!("<blob:{} bytes>", b.len())),
        ValueRef::Null => Value::Null,
    }
}

fn sanitize(label: &str) -> String {
    label
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// Un caso ejecutable: base temporal aislada y router apuntando a ella.
pub struct TestEnv {
    pub db: TempDb,
    router: Router,
    // Mantiene el turno del proceso mientras el caso vive.
    _guard: tokio::sync::OwnedMutexGuard<()>,
}

impl TestEnv {
    pub async fn new(label: &str) -> Self {
        let guard = Arc::clone(&ENV_GUARD).lock_owned().await;
        let db = TempDb::create(label);
        // SAFETY: el proceso está serializado por ENV_GUARD mientras este TestEnv
        // vive; ningún otro hilo lee ni escribe variables de entorno del caso.
        unsafe { std::env::set_var(DB_ENV, db.url()) };
        let router = backend::app();
        Self {
            db,
            router,
            _guard: guard,
        }
    }

    pub fn router(&self) -> &Router {
        &self.router
    }
}

/// Respuesta normalizada de una petición en proceso.
#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: BTreeMap<String, String>,
    pub body_text: String,
    pub body: Option<Value>,
}

impl HttpResponse {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
    }
}

/// Ejecuta una petición contra el router sin abrir puertos.
pub async fn send(router: &Router, spec: &RequestSpec) -> HttpResponse {
    let bytes = request_bytes(spec);
    let mut builder = Request::builder()
        .method(
            Method::from_bytes(spec.method.as_bytes())
                .unwrap_or_else(|e| panic!("método inválido {}: {e}", spec.method)),
        )
        .uri(&spec.path);

    let has_content_type = spec
        .headers
        .keys()
        .any(|key| key.eq_ignore_ascii_case("content-type"));
    if !bytes.is_empty() && !has_content_type {
        builder = builder.header("content-type", "application/json");
    }
    for (name, value) in &spec.headers {
        builder = builder.header(
            HeaderName::from_bytes(name.as_bytes())
                .unwrap_or_else(|e| panic!("cabecera inválida {name}: {e}")),
            HeaderValue::from_bytes(value.as_bytes())
                .unwrap_or_else(|e| panic!("valor inválido para {name}: {e}")),
        );
    }

    let request = builder
        .body(Body::from(bytes))
        .unwrap_or_else(|e| panic!("construir petición {} {}: {e}", spec.method, spec.path));

    let response = router
        .clone()
        .oneshot(request)
        .await
        .expect("el router en proceso no falla");
    let status = response.status().as_u16();
    let headers = response
        .headers()
        .iter()
        .map(|(name, value)| {
            (
                name.as_str().to_ascii_lowercase(),
                value.to_str().unwrap_or("<no utf8>").to_owned(),
            )
        })
        .collect();
    let collected = response
        .into_body()
        .collect()
        .await
        .expect("leer cuerpo de la respuesta")
        .to_bytes();
    let body_text = String::from_utf8_lossy(&collected).into_owned();
    let body = serde_json::from_slice(&collected).ok();

    HttpResponse {
        status,
        headers,
        body_text,
        body,
    }
}

fn request_bytes(spec: &RequestSpec) -> Vec<u8> {
    if let Some(raw) = &spec.body_raw {
        return raw.as_bytes().to_vec();
    }
    let Some(body) = &spec.body else {
        return Vec::new();
    };
    let mut body = body.clone();
    if let Some(pad) = &spec.pad {
        let Value::Object(map) = &mut body else {
            panic!("pad requiere un cuerpo JSON objeto");
        };
        map.insert(pad.field.clone(), Value::String("a".repeat(pad.bytes)));
    }
    serde_json::to_vec(&body).expect("serializar el cuerpo de la petición")
}
