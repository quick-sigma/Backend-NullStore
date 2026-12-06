//! Lectura del cuerpo JSON con los rechazos del contrato.

use axum::http::{HeaderMap, header::CONTENT_TYPE};
use serde_json::Value;

use crate::error::{AppError, AppResult};

/// Límite de cuerpo aceptado: 1 MiB.
pub const MAX_BODY: usize = 1024 * 1024;

/// Valida tamaño, Content-Type y sintaxis antes de entregar el JSON.
pub fn read_json(headers: &HeaderMap, bytes: &[u8]) -> AppResult<Value> {
    if bytes.len() > MAX_BODY {
        return Err(AppError::payload_too_large());
    }
    if let Some(content_type) = headers.get(CONTENT_TYPE) {
        let raw = content_type.to_str().unwrap_or("");
        let mime = raw.split(';').next().unwrap_or("").trim();
        if !mime.eq_ignore_ascii_case("application/json") {
            return Err(AppError::unsupported_media_type());
        }
    }
    if bytes.is_empty() {
        return Ok(Value::Null);
    }
    serde_json::from_slice(bytes).map_err(|_| AppError::malformed_json())
}
