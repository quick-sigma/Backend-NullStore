//! Dominio de productos: alta transaccional con imágenes y variantes,
//! lectura de ficha, listado, PATCH y DELETE.

use std::collections::HashMap;

use rusqlite::{Connection, OptionalExtension, params, params_from_iter, types::Value as SqlValue};
use serde_json::Value;

use crate::{
    clock,
    domain::variant::{self, SkuExclusion},
    error::{AppError, AppResult, FieldError},
    models::{ImageView, ListView, ProductView},
    payload, query, validate,
};

const ALLOWED: [&str; 9] = [
    "name",
    "description_md",
    "sku",
    "barcode",
    "brand",
    "status",
    "category_id",
    "images",
    "variants",
];
const IMMUTABLE: [&str; 3] = ["created_at", "updated_at", "id"];

struct ImageInput {
    url: String,
    alt: String,
    position: i64,
    is_primary: bool,
}

/// `POST /products`.
pub fn create(conn: &mut Connection, body: &Value) -> AppResult<ProductView> {
    let Some(map) = body.as_object() else {
        return Err(validation_single(
            "$",
            "invalid_value",
            "se esperaba un objeto",
        ));
    };
    let mut errors = Vec::new();
    payload::check_fields(map, &ALLOWED, &IMMUTABLE, "", &mut errors);

    let name = required(map, "name", &mut errors, validate::name);
    let sku = required(map, "sku", &mut errors, validate::sku);
    let barcode = required(map, "barcode", &mut errors, validate::barcode);
    let brand = required(map, "brand", &mut errors, validate_text);
    let status = required(map, "status", &mut errors, validate::status);
    let category_id = required(map, "category_id", &mut errors, validate_positive);

    let description_md = match map.get("description_md") {
        None => String::new(),
        Some(Value::String(text)) => text.clone(),
        Some(_) => {
            errors.push(FieldError::new(
                "description_md",
                "invalid_value",
                "description_md debe ser texto",
            ));
            String::new()
        }
    };

    let images = match map.get("images") {
        None => Vec::new(),
        Some(value) => parse_images(value, &mut errors),
    };

    let mut forest = match map.get("variants") {
        None => variant::ParsedForest::default(),
        Some(value) => variant::parse_array(value, &mut errors).unwrap_or_default(),
    };

    if !errors.is_empty() {
        return Err(AppError::validation(errors));
    }
    let (Some(name), Some(sku), Some(barcode), Some(brand), Some(status), Some(category_id)) =
        (name, sku, barcode, brand, status, category_id)
    else {
        return Err(validation_single("$", "invalid_value", "faltan campos"));
    };

    if !category_exists(conn, category_id).map_err(db_error)? {
        return Err(validation_single(
            "category_id",
            "not_found",
            "la categoría no existe",
        ));
    }
    if variant::sku_conflicts(conn, &sku, SkuExclusion::None).map_err(db_error)? {
        return Err(duplicate_sku());
    }

    variant::validate_explicit_parents(conn, None, &forest, &mut errors);
    if !errors.is_empty() {
        return Err(AppError::validation(errors));
    }

    let rate = variant::usd_rate(conn, &forest)?;
    variant::canonicalize_prices(&mut forest, rate, &mut errors);
    if !errors.is_empty() {
        return Err(AppError::validation(errors));
    }

    variant::ensure_payload_skus(
        conn,
        &forest.nodes,
        std::slice::from_ref(&sku),
        SkuExclusion::None,
    )?;

    let now = clock::now_rfc3339();
    let transaction = conn.transaction().map_err(db_error)?;
    transaction
        .execute(
            "INSERT INTO product
                (name, description_md, sku, barcode, brand, status, category_id, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                name,
                description_md,
                sku,
                barcode,
                brand,
                status,
                category_id,
                now,
                now
            ],
        )
        .map_err(constraint_error)?;
    let product_id = transaction.last_insert_rowid();
    transaction
        .execute(
            "INSERT INTO product_metric (product_id) VALUES (?1)",
            [product_id],
        )
        .map_err(db_error)?;
    for image in &images {
        transaction
            .execute(
                "INSERT INTO product_image (product_id, url, alt, position, is_primary)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    product_id,
                    image.url,
                    image.alt,
                    image.position,
                    i64::from(image.is_primary)
                ],
            )
            .map_err(db_error)?;
    }
    variant::insert_forest(&transaction, product_id, &forest).map_err(variant::db_error)?;
    transaction.commit().map_err(db_error)?;

    get(conn, product_id)
}

/// `GET /products/{id}`.
pub fn get(conn: &Connection, id: i64) -> AppResult<ProductView> {
    load_product(conn, id)
        .map_err(db_error)?
        .ok_or_else(AppError::not_found)
}

/// `GET /products/by-sku/{sku}`.
pub fn get_by_sku(conn: &Connection, sku: &str) -> AppResult<ProductView> {
    let id: Option<i64> = conn
        .query_row("SELECT id FROM product WHERE sku = ?1", [sku], |row| {
            row.get(0)
        })
        .optional()
        .map_err(db_error)?;
    let id = id.ok_or_else(AppError::not_found)?;
    get(conn, id)
}

/// `GET /products`.
pub fn list(
    conn: &Connection,
    params: &HashMap<String, String>,
) -> AppResult<ListView<ProductView>> {
    let list = query::parse(params, &["id", "name", "sku", "created_at", "updated_at"])?;
    let category_id = query::optional_id(params, "category_id")?;

    let total: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM product WHERE (?1 IS NULL OR category_id = ?1)",
            params![category_id],
            |row| row.get(0),
        )
        .map_err(db_error)?;

    let order = query::order_by(&list.sort);
    let sql = format!(
        "SELECT id FROM product WHERE (?1 IS NULL OR category_id = ?1)
         ORDER BY {order} LIMIT ?2 OFFSET ?3"
    );
    let mut statement = conn.prepare(&sql).map_err(db_error)?;
    let ids = statement
        .query_map(params![category_id, list.limit, list.offset], |row| {
            row.get::<_, i64>(0)
        })
        .map_err(db_error)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(db_error)?;

    let items = load_products(conn, &ids).map_err(db_error)?;
    Ok(ListView {
        items,
        total,
        limit: list.limit,
        offset: list.offset,
    })
}

/// `PATCH /products/{id}`.
pub fn update(conn: &Connection, id: i64, body: &Value) -> AppResult<ProductView> {
    if !product_exists(conn, id).map_err(db_error)? {
        return Err(AppError::not_found());
    }
    let Some(map) = body.as_object() else {
        return Err(validation_single(
            "$",
            "invalid_value",
            "se esperaba un objeto",
        ));
    };
    if map.is_empty() {
        return Err(AppError::bad_request());
    }

    let mut errors = Vec::new();
    payload::check_fields(map, &ALLOWED, &IMMUTABLE, "", &mut errors);

    let name = optional(map, "name", &mut errors, validate::name);
    let sku = optional(map, "sku", &mut errors, validate::sku);
    let barcode = optional(map, "barcode", &mut errors, validate::barcode);
    let brand = optional(map, "brand", &mut errors, validate_text);
    let status = optional(map, "status", &mut errors, validate::status);
    let category_id = optional(map, "category_id", &mut errors, validate_positive);
    let description_md = match map.get("description_md") {
        None => None,
        Some(Value::String(text)) => Some(text.clone()),
        Some(_) => {
            errors.push(FieldError::new(
                "description_md",
                "invalid_value",
                "description_md debe ser texto",
            ));
            None
        }
    };
    for key in ["images", "variants"] {
        if map.contains_key(key) {
            errors.push(FieldError::new(
                key,
                "unknown_field",
                "campo no editable en PATCH",
            ));
        }
    }

    if !errors.is_empty() {
        return Err(AppError::validation(errors));
    }

    if let Some(category_id) = category_id
        && !category_exists(conn, category_id).map_err(db_error)?
    {
        return Err(validation_single(
            "category_id",
            "not_found",
            "la categoría no existe",
        ));
    }
    if let Some(sku) = &sku
        && variant::sku_conflicts(conn, sku, SkuExclusion::Product(id)).map_err(db_error)?
    {
        return Err(duplicate_sku());
    }

    let mut sets = Vec::new();
    let mut values: Vec<SqlValue> = Vec::new();
    if let Some(name) = name {
        sets.push("name = ?");
        values.push(SqlValue::Text(name));
    }
    if let Some(description_md) = description_md {
        sets.push("description_md = ?");
        values.push(SqlValue::Text(description_md));
    }
    if let Some(sku) = sku {
        sets.push("sku = ?");
        values.push(SqlValue::Text(sku));
    }
    if let Some(barcode) = barcode {
        sets.push("barcode = ?");
        values.push(SqlValue::Text(barcode));
    }
    if let Some(brand) = brand {
        sets.push("brand = ?");
        values.push(SqlValue::Text(brand));
    }
    if let Some(status) = status {
        sets.push("status = ?");
        values.push(SqlValue::Text(status));
    }
    if let Some(category_id) = category_id {
        sets.push("category_id = ?");
        values.push(SqlValue::Integer(category_id));
    }
    if sets.is_empty() {
        return Err(AppError::bad_request());
    }
    sets.push("updated_at = ?");
    values.push(SqlValue::Text(clock::now_rfc3339()));
    values.push(SqlValue::Integer(id));
    conn.execute(
        &format!("UPDATE product SET {} WHERE id = ?", sets.join(", ")),
        params_from_iter(values),
    )
    .map_err(constraint_error)?;

    get(conn, id)
}

/// `DELETE /products/{id}`: 409 si conserva variantes.
pub fn delete(conn: &mut Connection, id: i64) -> AppResult<()> {
    if !product_exists(conn, id).map_err(db_error)? {
        return Err(AppError::not_found());
    }
    let has_variants: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM variant WHERE product_id = ?1)",
            [id],
            |row| row.get(0),
        )
        .map_err(db_error)?;
    if has_variants {
        return Err(AppError::conflict(
            "id",
            "has_variants",
            "el producto tiene variantes",
        ));
    }
    let transaction = conn.transaction().map_err(db_error)?;
    transaction
        .execute("DELETE FROM product_metric WHERE product_id = ?1", [id])
        .map_err(db_error)?;
    transaction
        .execute("DELETE FROM product_image WHERE product_id = ?1", [id])
        .map_err(db_error)?;
    transaction
        .execute("DELETE FROM product WHERE id = ?1", [id])
        .map_err(db_error)?;
    transaction.commit().map_err(db_error)?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Auxiliares
// ---------------------------------------------------------------------------

struct ProductRow {
    id: i64,
    name: String,
    description_md: String,
    sku: String,
    barcode: String,
    brand: String,
    status: String,
    category_id: i64,
    created_at: String,
    updated_at: String,
}

fn load_product(conn: &Connection, id: i64) -> rusqlite::Result<Option<ProductView>> {
    Ok(load_products(conn, &[id])?.into_iter().next())
}

/// Ficha de varios productos en tres consultas, conservando el orden pedido.
fn load_products(conn: &Connection, ids: &[i64]) -> rusqlite::Result<Vec<ProductView>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }

    let placeholders = vec!["?"; ids.len()].join(",");
    let mut statement = conn.prepare(&format!(
        "SELECT id, name, description_md, sku, barcode, brand, status, category_id,
                created_at, updated_at
         FROM product WHERE id IN ({placeholders}) ORDER BY id"
    ))?;
    let rows = statement
        .query_map(params_from_iter(ids.iter().copied()), |row| {
            Ok(ProductRow {
                id: row.get(0)?,
                name: row.get(1)?,
                description_md: row.get(2)?,
                sku: row.get(3)?,
                barcode: row.get(4)?,
                brand: row.get(5)?,
                status: row.get(6)?,
                category_id: row.get(7)?,
                created_at: row.get(8)?,
                updated_at: row.get(9)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }

    let images = load_images(conn, ids)?;
    let variants = variant::load_rows_for_products(conn, ids)?;

    let mut by_id: HashMap<i64, ProductView> = rows
        .into_iter()
        .map(|row| {
            let product_variants = variants.get(&row.id).map(Vec::as_slice).unwrap_or(&[]);
            let view = ProductView {
                id: row.id,
                name: row.name,
                description_md: row.description_md,
                sku: row.sku,
                barcode: row.barcode,
                brand: row.brand,
                status: row.status,
                category_id: row.category_id,
                created_at: row.created_at,
                updated_at: row.updated_at,
                images: images.get(&row.id).cloned().unwrap_or_default(),
                variants: variant::build_full_tree(product_variants, false),
            };
            (row.id, view)
        })
        .collect();

    Ok(ids.iter().filter_map(|id| by_id.remove(id)).collect())
}

fn load_images(conn: &Connection, ids: &[i64]) -> rusqlite::Result<HashMap<i64, Vec<ImageView>>> {
    let placeholders = vec!["?"; ids.len()].join(",");
    let mut statement = conn.prepare(&format!(
        "SELECT product_id, id, url, alt, position, is_primary FROM product_image
         WHERE product_id IN ({placeholders}) ORDER BY product_id, position, id"
    ))?;
    let rows = statement.query_map(params_from_iter(ids.iter().copied()), |row| {
        Ok((
            row.get::<_, i64>(0)?,
            ImageView {
                id: row.get(1)?,
                url: row.get(2)?,
                alt: row.get(3)?,
                position: row.get(4)?,
                is_primary: row.get::<_, i64>(5)? != 0,
            },
        ))
    })?;
    let mut grouped: HashMap<i64, Vec<ImageView>> = HashMap::new();
    for row in rows {
        let (product_id, image) = row?;
        grouped.entry(product_id).or_default().push(image);
    }
    Ok(grouped)
}

fn parse_images(value: &Value, errors: &mut Vec<FieldError>) -> Vec<ImageInput> {
    let Some(items) = value.as_array() else {
        errors.push(FieldError::new(
            "images",
            "invalid_value",
            "images debe ser un array",
        ));
        return Vec::new();
    };
    let mut images = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let path = format!("images[{index}]");
        let Some(map) = item.as_object() else {
            errors.push(FieldError::new(
                path,
                "invalid_value",
                "se esperaba un objeto",
            ));
            continue;
        };
        payload::check_fields(
            map,
            &["url", "alt", "position", "is_primary"],
            &[],
            &path,
            errors,
        );
        let url = match map.get("url") {
            Some(value) => match validate::image_url(value, &payload::path(&path, "url")) {
                Ok(url) => url,
                Err(error) => {
                    errors.push(error);
                    continue;
                }
            },
            None => {
                errors.push(FieldError::new(
                    payload::path(&path, "url"),
                    "invalid_url",
                    "url es obligatoria",
                ));
                continue;
            }
        };
        let alt = match map.get("alt") {
            None => String::new(),
            Some(Value::String(text)) => text.clone(),
            Some(_) => {
                errors.push(FieldError::new(
                    payload::path(&path, "alt"),
                    "invalid_value",
                    "alt debe ser texto",
                ));
                String::new()
            }
        };
        let position = match map.get("position") {
            None => 0,
            Some(value) => match value.as_i64() {
                Some(position) if position >= 0 => position,
                _ => {
                    errors.push(FieldError::new(
                        payload::path(&path, "position"),
                        "invalid_value",
                        "position debe ser un entero no negativo",
                    ));
                    0
                }
            },
        };
        let is_primary = match map.get("is_primary") {
            None => false,
            Some(Value::Bool(flag)) => *flag,
            Some(_) => {
                errors.push(FieldError::new(
                    payload::path(&path, "is_primary"),
                    "invalid_value",
                    "is_primary debe ser booleano",
                ));
                false
            }
        };
        images.push(ImageInput {
            url,
            alt,
            position,
            is_primary,
        });
    }

    if images.iter().filter(|image| image.is_primary).count() > 1 {
        errors.push(FieldError::new(
            "images",
            "multiple_primary",
            "solo una imagen puede ser primaria",
        ));
    }
    let mut positions = std::collections::HashSet::new();
    if images.iter().any(|image| !positions.insert(image.position)) {
        errors.push(FieldError::new(
            "images",
            "duplicate_position",
            "las posiciones de imagen deben ser únicas",
        ));
    }
    images
}

fn required<T>(
    map: &serde_json::Map<String, Value>,
    key: &str,
    errors: &mut Vec<FieldError>,
    validate: impl Fn(&Value, &str) -> Result<T, FieldError>,
) -> Option<T> {
    match map.get(key) {
        Some(value) => match validate(value, key) {
            Ok(value) => Some(value),
            Err(error) => {
                errors.push(error);
                None
            }
        },
        None => {
            errors.push(FieldError::new(key, "invalid_value", "campo obligatorio"));
            None
        }
    }
}

fn optional<T>(
    map: &serde_json::Map<String, Value>,
    key: &str,
    errors: &mut Vec<FieldError>,
    validate: impl Fn(&Value, &str) -> Result<T, FieldError>,
) -> Option<T> {
    match map.get(key) {
        None => None,
        Some(value) => match validate(value, key) {
            Ok(value) => Some(value),
            Err(error) => {
                errors.push(error);
                None
            }
        },
    }
}

fn validate_text(value: &Value, field: &str) -> Result<String, FieldError> {
    match value.as_str() {
        Some(text) if !text.is_empty() => Ok(text.to_owned()),
        _ => Err(FieldError::new(
            field,
            "invalid_value",
            "se esperaba texto no vacío",
        )),
    }
}

fn validate_positive(value: &Value, field: &str) -> Result<i64, FieldError> {
    match value.as_i64() {
        Some(number) if number >= 1 => Ok(number),
        _ => Err(FieldError::new(
            field,
            "invalid_value",
            "se esperaba un entero positivo",
        )),
    }
}

fn category_exists(conn: &Connection, id: i64) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM category WHERE id = ?1)",
        [id],
        |row| row.get(0),
    )
}

fn product_exists(conn: &Connection, id: i64) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM product WHERE id = ?1)",
        [id],
        |row| row.get(0),
    )
}

fn duplicate_sku() -> AppError {
    AppError::conflict("sku", "duplicate_sku", "el sku ya está en uso")
}

fn validation_single(field: &str, code: &str, message: &str) -> AppError {
    AppError::validation(vec![FieldError::new(field, code, message)])
}

fn db_error(error: rusqlite::Error) -> AppError {
    tracing::error!(%error, "error de base de datos en productos");
    AppError::internal("error de base de datos en productos")
}

fn constraint_error(error: rusqlite::Error) -> AppError {
    if let rusqlite::Error::SqliteFailure(failure, _) = &error
        && failure.code == rusqlite::ErrorCode::ConstraintViolation
    {
        return duplicate_sku();
    }
    db_error(error)
}
