//! Utilidades de payload JSON: campos desconocidos e inmutables.

use serde_json::{Map, Value};

use crate::error::FieldError;

/// Ruta de campo anidada: `variants[1].sku`.
pub fn path(prefix: &str, key: &str) -> String {
    if prefix.is_empty() {
        key.to_owned()
    } else {
        format!("{prefix}.{key}")
    }
}

/// Índice de array: `images[0]`.
pub fn index(prefix: &str, position: usize) -> String {
    format!("{prefix}[{position}]")
}

/// Añade un error `unknown_field` por cada clave no declarada y un
/// `immutable_field` por cada clave conocida pero no modificable.
pub fn check_fields(
    map: &Map<String, Value>,
    allowed: &[&str],
    immutable: &[&str],
    prefix: &str,
    errors: &mut Vec<FieldError>,
) {
    for key in map.keys() {
        if immutable.contains(&key.as_str()) {
            errors.push(FieldError::new(
                path(prefix, key),
                "immutable_field",
                "campo inmutable",
            ));
        } else if !allowed.contains(&key.as_str()) {
            errors.push(FieldError::new(
                path(prefix, key),
                "unknown_field",
                "campo desconocido",
            ));
        }
    }
}

/// Objeto obligatorio; `$field` se usa como ruta del error.
pub fn required_object<'a>(
    value: &'a Value,
    field: &str,
) -> Result<&'a Map<String, Value>, FieldError> {
    value
        .as_object()
        .ok_or_else(|| FieldError::new(field, "invalid_value", "se esperaba un objeto JSON"))
}

/// Entero positivo o `null` para referencias opcionales.
pub fn positive_id(value: &Value, field: &str) -> Result<i64, FieldError> {
    match value.as_i64() {
        Some(id) if id >= 1 => Ok(id),
        _ => Err(FieldError::new(
            field,
            "invalid_value",
            "la referencia debe ser un entero positivo",
        )),
    }
}

/// Cadena opcional: `None` si la clave no está; error si está y no es texto.
pub fn optional_string(
    map: &Map<String, Value>,
    key: &str,
    prefix: &str,
) -> Result<Option<String>, FieldError> {
    match map.get(key) {
        None => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(FieldError::new(
            path(prefix, key),
            "invalid_value",
            "se esperaba texto",
        )),
    }
}
