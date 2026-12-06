//! Aserciones del contrato observable.
//!
//! Se evalúan todas las expectativas de un caso y se acumulan los fallos: el
//! runner nunca se detiene en el primero. Un fallo describe qué se esperaba y
//! qué llegó, para que el reporte sea accionable sin abrir el código.

use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Value, json};

use crate::common::{
    golden::Expect,
    harness::{HttpResponse, TempDb},
};

/// Diferencia entre lo declarado y lo observado.
#[derive(Debug, Clone)]
pub struct Mismatch {
    pub expectation: String,
    pub expected: String,
    pub actual: String,
}

impl Mismatch {
    pub fn new(
        expectation: impl Into<String>,
        expected: impl Into<String>,
        actual: impl Into<String>,
    ) -> Self {
        Self {
            expectation: expectation.into(),
            expected: expected.into(),
            actual: actual.into(),
        }
    }
}

static RFC3339: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d+)?(Z|[+-]\d{2}:\d{2})$")
        .expect("regex RFC3339")
});

/// Comprueba una respuesta completa contra su \`expect\`.
pub fn check(expect: &Expect, response: &HttpResponse, db: &TempDb) -> Vec<Mismatch> {
    let mut failures = Vec::new();

    if response.status != expect.status {
        failures.push(Mismatch::new(
            "status",
            expect.status.to_string(),
            format!("{} ({})", response.status, status_name(response.status)),
        ));
    }

    if let Some(body) = &expect.body {
        check_body(body, response, &mut failures);
    }

    for (name, value) in &expect.headers {
        match response.header(name) {
            None => failures.push(Mismatch::new(
                format!("header {name}"),
                value.clone(),
                "<ausente>",
            )),
            Some(actual) if !actual.eq_ignore_ascii_case(value) => failures.push(Mismatch::new(
                format!("header {name}"),
                value.clone(),
                actual.to_owned(),
            )),
            Some(_) => {}
        }
    }

    for (table, expected) in &expect.db {
        let actual = db.table_count(table);
        if actual != *expected {
            failures.push(Mismatch::new(
                format!("db.{table}"),
                expected.to_string(),
                actual.to_string(),
            ));
        }
    }

    for (table, expected_rows) in &expect.db_rows {
        check_rows(table, expected_rows, db, &mut failures);
    }

    failures
}

fn check_body(expected: &Value, response: &HttpResponse, failures: &mut Vec<Mismatch>) {
    let Some(actual) = &response.body else {
        let text = response.body_text.trim();
        let received = if text.is_empty() {
            "<cuerpo vacío>".to_owned()
        } else {
            brief(&Value::String(text.to_owned()))
        };
        failures.push(Mismatch::new("body", "JSON", received));
        return;
    };

    match expected {
        Value::Object(map) => {
            if let Some(errors) = map.get("errors") {
                check_errors(errors, actual, failures);
            }
            for (key, value) in map {
                if key == "errors" {
                    continue;
                }
                check_subset(value, actual.get(key), key, failures);
            }
        }
        other => check_subset(other, Some(actual), "$", failures),
    }
}

fn check_errors(expected: &Value, actual: &Value, failures: &mut Vec<Mismatch>) {
    let Some(expected_errors) = expected.as_array() else {
        failures.push(Mismatch::new(
            "body.errors",
            "array de errores",
            brief(expected),
        ));
        return;
    };
    let actual_errors = actual
        .get("errors")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    if expected_errors.is_empty() {
        if !actual_errors.is_empty() {
            failures.push(Mismatch::new(
                "body.errors",
                "[]",
                brief(&Value::Array(actual_errors)),
            ));
        }
        return;
    }

    for expected_error in expected_errors {
        let Some(expected_map) = expected_error.as_object() else {
            continue;
        };
        let found = actual_errors.iter().any(|candidate| {
            candidate.as_object().is_some_and(|candidate| {
                expected_map
                    .iter()
                    .all(|(key, expected_value)| candidate.get(key) == Some(expected_value))
            })
        });
        if !found {
            failures.push(Mismatch::new(
                "body.errors",
                format!("un error con {expected_error}"),
                brief(&Value::Array(actual_errors.clone())),
            ));
        }
    }
}

fn check_subset(
    expected: &Value,
    actual: Option<&Value>,
    path: &str,
    failures: &mut Vec<Mismatch>,
) {
    let Some(actual) = actual else {
        failures.push(Mismatch::new(path, brief(expected), "<ausente>"));
        return;
    };

    if let Some(is_placeholder) = placeholder_matches(expected, actual) {
        if !is_placeholder {
            failures.push(Mismatch::new(path, brief(expected), brief(actual)));
        }
        return;
    }

    match expected {
        Value::Object(expected_map) => {
            let Some(actual_map) = actual.as_object() else {
                failures.push(Mismatch::new(path, "objeto", brief(actual)));
                return;
            };
            for (key, value) in expected_map {
                let child = if path == "$" {
                    key.clone()
                } else {
                    format!("{path}.{key}")
                };
                check_subset(value, actual_map.get(key), &child, failures);
            }
        }
        Value::Array(expected_items) => {
            let Some(actual_items) = actual.as_array() else {
                failures.push(Mismatch::new(path, "array", brief(actual)));
                return;
            };
            if expected_items.len() != actual_items.len() {
                failures.push(Mismatch::new(
                    format!("{path}.length"),
                    expected_items.len().to_string(),
                    actual_items.len().to_string(),
                ));
            }
            for (index, expected_item) in expected_items.iter().enumerate() {
                let Some(actual_item) = actual_items.get(index) else {
                    continue;
                };
                check_subset(
                    expected_item,
                    Some(actual_item),
                    &format!("{path}[{index}]"),
                    failures,
                );
            }
        }
        _ => {
            if expected != actual {
                failures.push(Mismatch::new(path, brief(expected), brief(actual)));
            }
        }
    }
}

/// \`Some(true)\` si coincide, \`Some(false)\` si es un placeholder que no casa,
/// \`None\` si no es un placeholder y hay que comparar estructura.
fn placeholder_matches(expected: &Value, actual: &Value) -> Option<bool> {
    // El golden usa las dos formas: cadena ("$id") y objeto de una clave ({"$id": ...}).
    if let Value::String(token) = expected {
        return match token.as_str() {
            "$id" => Some(id_matches(actual)),
            "$rfc3339" => Some(rfc3339_matches(actual)),
            "$any" => Some(!actual.is_null()),
            _ => None,
        };
    }

    let Value::Object(map) = expected else {
        return None;
    };
    if map.len() != 1 {
        return None;
    }

    if map.contains_key("$id") {
        return Some(id_matches(actual));
    }
    if map.contains_key("$rfc3339") {
        return Some(rfc3339_matches(actual));
    }
    if map.contains_key("$any") {
        return Some(!actual.is_null());
    }
    if let Some(bound) = map.get("$gt") {
        return Some(match (bound, actual) {
            (Value::Number(bound), Value::Number(actual)) => actual.as_f64() > bound.as_f64(),
            (Value::String(bound), Value::String(actual)) => actual > bound,
            _ => false,
        });
    }
    None
}

fn id_matches(actual: &Value) -> bool {
    actual.as_u64().is_some_and(|id| id >= 1) || actual.as_i64().is_some_and(|id| id >= 1)
}

fn rfc3339_matches(actual: &Value) -> bool {
    actual.as_str().is_some_and(|text| RFC3339.is_match(text))
}

fn check_rows(table: &str, expected_rows: &[Value], db: &TempDb, failures: &mut Vec<Mismatch>) {
    let actual_rows = db.table_rows(table);
    if expected_rows.is_empty() {
        if !actual_rows.is_empty() {
            failures.push(Mismatch::new(
                format!("db_rows.{table}"),
                "ninguna fila",
                format!("{} filas", actual_rows.len()),
            ));
        }
        return;
    }

    for expected in expected_rows {
        let Some(expected_map) = expected.as_object() else {
            continue;
        };
        let matches = actual_rows
            .iter()
            .filter(|actual| {
                expected_map.iter().all(|(column, expected_value)| {
                    actual
                        .get(column)
                        .is_some_and(|actual_value| value_matches(expected_value, actual_value))
                })
            })
            .count();
        if matches != 1 {
            failures.push(Mismatch::new(
                format!("db_rows.{table}"),
                format!("exactamente una fila {}", brief(expected)),
                format!(
                    "{matches} filas coinciden; tabla = {}",
                    brief_rows(&actual_rows)
                ),
            ));
        }
    }
}

fn value_matches(expected: &Value, actual: &Value) -> bool {
    match placeholder_matches(expected, actual) {
        Some(result) => result,
        None => expected == actual,
    }
}

fn brief_rows(rows: &[std::collections::BTreeMap<String, Value>]) -> Value {
    Value::Array(
        rows.iter()
            .cloned()
            .map(|row| Value::Object(row.into_iter().collect()))
            .collect(),
    )
}

fn brief(value: &Value) -> String {
    let text = serde_json::to_string(value).unwrap_or_else(|_| "<no serializable>".to_owned());
    if text.chars().count() > 400 {
        let truncated: String = text.chars().take(400).collect();
        format!("{truncated}…")
    } else {
        text
    }
}

fn status_name(status: u16) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        204 => "No Content",
        400 => "Bad Request",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        413 => "Payload Too Large",
        415 => "Unsupported Media Type",
        422 => "Unprocessable Entity",
        500 => "Internal Server Error",
        503 => "Service Unavailable",
        _ => "desconocido",
    }
}

/// Cuerpo mínimo con el que el reporte resume un caso.
pub fn describe_expect(expect: &Expect) -> String {
    let mut summary = format!("status {}", expect.status);
    if let Some(body) = &expect.body {
        summary.push_str(&format!(", body ⊇ {}", brief(body)));
    }
    if !expect.db.is_empty() {
        summary.push_str(&format!(", db = {}", json!(expect.db)));
    }
    if !expect.db_rows.is_empty() {
        summary.push_str(&format!(", db_rows = {}", json!(expect.db_rows)));
    }
    summary
}
