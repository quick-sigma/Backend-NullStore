//! Parámetros de listado comunes: paginación y orden.

use std::collections::HashMap;

use crate::error::{AppError, AppResult, FieldError};

/// Orden solicitado.
#[derive(Debug, Clone)]
pub struct Sort {
    pub field: String,
    pub descending: bool,
}

/// Paginación y orden ya validados.
#[derive(Debug, Clone)]
pub struct ListQuery {
    pub limit: i64,
    pub offset: i64,
    pub sort: Sort,
}

/// Valida `limit`, `offset` y `sort` contra los campos permitidos.
pub fn parse(params: &HashMap<String, String>, allowed_sorts: &[&str]) -> AppResult<ListQuery> {
    let limit = match params.get("limit") {
        None => 20,
        Some(raw) => match raw.parse::<i64>() {
            Ok(value) if (1..=100).contains(&value) => value,
            _ => {
                return Err(AppError::validation(vec![FieldError::new(
                    "limit",
                    "invalid_limit",
                    "limit debe ser un entero entre 1 y 100",
                )]));
            }
        },
    };

    let offset = match params.get("offset") {
        None => 0,
        Some(raw) => match raw.parse::<i64>() {
            Ok(value) if value >= 0 => value,
            _ => {
                return Err(AppError::validation(vec![FieldError::new(
                    "offset",
                    "invalid_offset",
                    "offset debe ser un entero mayor o igual que 0",
                )]));
            }
        },
    };

    let raw_sort = params.get("sort").map(String::as_str).unwrap_or("id");
    let (field, descending) = match raw_sort.strip_prefix('-') {
        Some(rest) => (rest, true),
        None => (raw_sort, false),
    };
    if !allowed_sorts.contains(&field) {
        return Err(AppError::validation(vec![FieldError::new(
            "sort",
            "invalid_sort",
            format!("sort debe ser uno de {}", allowed_sorts.join(", ")),
        )]));
    }

    Ok(ListQuery {
        limit,
        offset,
        sort: Sort {
            field: field.to_owned(),
            descending,
        },
    })
}

/// Id opcional de filtro; rechaza negativos o valores no numéricos.
pub fn optional_id(params: &HashMap<String, String>, key: &str) -> AppResult<Option<i64>> {
    match params.get(key) {
        None => Ok(None),
        Some(raw) => match raw.parse::<i64>() {
            Ok(value) if value >= 1 => Ok(Some(value)),
            _ => Err(AppError::validation(vec![FieldError::new(
                key,
                "invalid_value",
                format!("{key} debe ser un entero positivo"),
            )])),
        },
    }
}

/// Cláusula `ORDER BY` segura: el campo ya está en lista blanca.
pub fn order_by(sort: &Sort) -> String {
    format!(
        "{} {}",
        sort.field,
        if sort.descending { "DESC" } else { "ASC" }
    )
}
