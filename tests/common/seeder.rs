//! Siembra el \`given\` de un caso con SQL directo.
//!
//! Nunca usa la API bajo test: el estado previo debe existir aunque los
//! handlers estén rotos o ausentes. Las referencias simbólicas (\`ref\`) se
//! resuelven a ids deterministas en orden de inserción (1, 2, …), salvo que el
//! fixture declare \`id\` explícito.

use std::collections::HashMap;

use rusqlite::{Connection, params};
use serde_json::{Map, Value};

use crate::common::harness::TempDb;

/// Timestamp fijo para las filas sembradas: los casos no dependen del reloj.
pub const SEED_TIMESTAMP: &str = "2026-01-01T00:00:00Z";

type Refs = HashMap<String, i64>;

/// Inserta todo el \`given\` de un caso.
pub fn seed(db: &TempDb, given: Option<&Value>) -> Result<(), String> {
    let Some(given) = given else {
        return Ok(());
    };
    let given = given
        .as_object()
        .ok_or_else(|| "given debe ser un objeto".to_owned())?;
    let conn = db.connect();
    let mut refs = Refs::new();

    seed_categories(&conn, given, &mut refs)?;
    seed_products(&conn, given, &mut refs)?;
    seed_images(&conn, given, &refs)?;
    seed_top_variants(&conn, given, &mut refs)?;
    seed_metrics(&conn, given, &refs)?;
    seed_rates(&conn, given)?;

    if let Some(statements) = given.get("sql") {
        let statements = statements
            .as_array()
            .ok_or_else(|| "given.sql debe ser un array".to_owned())?;
        for (index, statement) in statements.iter().enumerate() {
            let sql = statement
                .as_str()
                .ok_or_else(|| format!("given.sql[{index}] debe ser texto"))?;
            conn.execute_batch(sql)
                .map_err(|e| format!("given.sql[{index}]: {e}"))?;
        }
    }

    Ok(())
}

fn seed_categories(
    conn: &Connection,
    given: &Map<String, Value>,
    refs: &mut Refs,
) -> Result<(), String> {
    let Some(items) = array(given, "categories") else {
        return Ok(());
    };

    let mut pending: Vec<&Value> = items.iter().collect();
    while !pending.is_empty() {
        let mut deferred = Vec::new();
        let mut progressed = false;

        for item in pending {
            let obj = item
                .as_object()
                .ok_or_else(|| "cada categoría debe ser un objeto".to_owned())?;
            let parent = match parent_of(obj, refs)? {
                Parent::Ready(parent) => parent,
                Parent::Deferred => {
                    deferred.push(item);
                    continue;
                }
            };

            let name = text(obj, "name")?;
            let slug = text(obj, "slug")?;
            let explicit_id = obj.get("id").and_then(Value::as_i64);
            conn.execute(
                "INSERT INTO category (id, parent_id, name, slug) VALUES (?1, ?2, ?3, ?4)",
                params![explicit_id, parent, name, slug],
            )
            .map_err(|e| format!("insertar categoría {slug}: {e}"))?;
            register(obj, conn.last_insert_rowid(), refs)?;
            progressed = true;
        }

        if !progressed && !deferred.is_empty() {
            return Err(format!(
                "categorías con parent_ref no resoluble: {}",
                deferred
                    .iter()
                    .filter_map(|item| item.get("ref").and_then(Value::as_str))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        pending = deferred;
    }
    Ok(())
}

fn seed_products(
    conn: &Connection,
    given: &Map<String, Value>,
    refs: &mut Refs,
) -> Result<(), String> {
    let Some(items) = array(given, "products") else {
        return Ok(());
    };

    for item in items {
        let obj = item
            .as_object()
            .ok_or_else(|| "cada producto debe ser un objeto".to_owned())?;
        let sku = text(obj, "sku")?;
        let category_id = required_id(obj.get("category_id"), refs)
            .map_err(|e| format!("producto {sku}: {e}"))?;
        let explicit_id = obj.get("id").and_then(Value::as_i64);
        let created_at = optional_text(obj, "created_at").unwrap_or(SEED_TIMESTAMP);
        let updated_at = optional_text(obj, "updated_at").unwrap_or(SEED_TIMESTAMP);
        let description = optional_text(obj, "description_md").unwrap_or_default();

        conn.execute(
            "INSERT INTO product
                (id, name, description_md, sku, barcode, brand, status, category_id, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                explicit_id,
                text(obj, "name")?,
                description,
                sku,
                text(obj, "barcode")?,
                text(obj, "brand")?,
                text(obj, "status")?,
                category_id,
                created_at,
                updated_at,
            ],
        )
        .map_err(|e| format!("insertar producto {sku}: {e}"))?;
        let product_id = conn.last_insert_rowid();
        register(obj, product_id, refs)?;

        if let Some(images) = array(obj, "images") {
            for image in images {
                insert_image(conn, image, product_id)?;
            }
        }
        if let Some(variants) = array(obj, "variants") {
            for variant in variants {
                insert_variant_tree(conn, variant, product_id, None, refs)?;
            }
        }
    }
    Ok(())
}

fn seed_images(conn: &Connection, given: &Map<String, Value>, refs: &Refs) -> Result<(), String> {
    let Some(items) = array(given, "images") else {
        return Ok(());
    };
    for item in items {
        let obj = item
            .as_object()
            .ok_or_else(|| "cada imagen debe ser un objeto".to_owned())?;
        let product_id = match obj.get("product_ref") {
            Some(reference) => lookup(reference, refs)?,
            None => required_id(obj.get("product_id"), refs)?,
        };
        insert_image(conn, item, product_id)?;
    }
    Ok(())
}

fn insert_image(conn: &Connection, item: &Value, product_id: i64) -> Result<(), String> {
    let obj = item
        .as_object()
        .ok_or_else(|| "cada imagen debe ser un objeto".to_owned())?;
    let url = text(obj, "url")?;
    conn.execute(
        "INSERT INTO product_image (product_id, url, alt, position, is_primary)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            product_id,
            url,
            optional_text(obj, "alt").unwrap_or_default(),
            obj.get("position").and_then(Value::as_i64).unwrap_or(0),
            bool_int(
                obj.get("is_primary")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
            ),
        ],
    )
    .map_err(|e| format!("insertar imagen {url}: {e}"))?;
    Ok(())
}

fn seed_top_variants(
    conn: &Connection,
    given: &Map<String, Value>,
    refs: &mut Refs,
) -> Result<(), String> {
    let Some(items) = array(given, "variants") else {
        return Ok(());
    };
    for item in items {
        let obj = item
            .as_object()
            .ok_or_else(|| "cada variante debe ser un objeto".to_owned())?;
        let product_id = match obj.get("product_ref") {
            Some(reference) => lookup(reference, refs)?,
            None => required_id(obj.get("product_id"), refs)?,
        };
        insert_variant_tree(conn, item, product_id, None, refs)?;
    }
    Ok(())
}

fn insert_variant_tree(
    conn: &Connection,
    item: &Value,
    product_id: i64,
    inherited_parent: Option<i64>,
    refs: &mut Refs,
) -> Result<(), String> {
    let obj = item
        .as_object()
        .ok_or_else(|| "cada variante debe ser un objeto".to_owned())?;
    let sku = text(obj, "sku")?;

    let parent = if let Some(reference) = obj.get("parent_ref") {
        Some(lookup(reference, refs)?)
    } else if obj.get("parent_id").is_some() {
        match obj.get("parent_id") {
            Some(Value::Null) => None,
            value => Some(required_id(value, refs)?),
        }
    } else {
        inherited_parent
    };

    let attrs = match obj.get("attrs") {
        Some(attrs) if !attrs.is_null() => {
            serde_json::to_string(attrs).map_err(|e| e.to_string())?
        }
        _ => "{}".to_owned(),
    };
    let price = obj
        .get("price_clp")
        .and_then(Value::as_i64)
        .ok_or_else(|| format!("variante {sku}: falta price_clp entero"))?;

    conn.execute(
        "INSERT INTO variant (product_id, parent_id, sku, barcode, price_clp, attrs)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![product_id, parent, sku, text(obj, "barcode")?, price, attrs],
    )
    .map_err(|e| format!("insertar variante {sku}: {e}"))?;
    let variant_id = conn.last_insert_rowid();
    if let Some(reference) = obj.get("ref") {
        let name = reference
            .as_str()
            .ok_or_else(|| format!("variante {sku}: ref debe ser texto"))?;
        refs.insert(name.to_owned(), variant_id);
    }

    if let Some(children) = array(obj, "children") {
        for child in children {
            insert_variant_tree(conn, child, product_id, Some(variant_id), refs)?;
        }
    }
    Ok(())
}

fn seed_metrics(conn: &Connection, given: &Map<String, Value>, refs: &Refs) -> Result<(), String> {
    let Some(items) = array(given, "metrics") else {
        return Ok(());
    };
    for item in items {
        let obj = item
            .as_object()
            .ok_or_else(|| "cada métrica debe ser un objeto".to_owned())?;
        let product_id = match obj.get("product_ref") {
            Some(reference) => lookup(reference, refs)?,
            None => required_id(obj.get("product_id"), refs)?,
        };
        conn.execute(
            "INSERT OR REPLACE INTO product_metric
                (product_id, views, add_to_cart, purchases, rating_avg, rating_count)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                product_id,
                obj.get("views").and_then(Value::as_i64).unwrap_or(0),
                obj.get("add_to_cart").and_then(Value::as_i64).unwrap_or(0),
                obj.get("purchases").and_then(Value::as_i64).unwrap_or(0),
                obj.get("rating_avg").and_then(Value::as_f64).unwrap_or(0.0),
                obj.get("rating_count").and_then(Value::as_i64).unwrap_or(0),
            ],
        )
        .map_err(|e| format!("insertar métrica del producto {product_id}: {e}"))?;
    }
    Ok(())
}

fn seed_rates(conn: &Connection, given: &Map<String, Value>) -> Result<(), String> {
    let Some(items) = array(given, "exchange_rates") else {
        return Ok(());
    };
    for item in items {
        let obj = item
            .as_object()
            .ok_or_else(|| "cada tasa debe ser un objeto".to_owned())?;
        let rate = obj
            .get("rate")
            .and_then(Value::as_f64)
            .ok_or_else(|| "la tasa necesita un rate numérico".to_owned())?;
        conn.execute(
            "INSERT OR REPLACE INTO exchange_rate (base, quote, rate, fetched_at, valid_until)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                text(obj, "base")?,
                text(obj, "quote")?,
                rate,
                optional_text(obj, "fetched_at").unwrap_or(SEED_TIMESTAMP),
                text(obj, "valid_until")?,
            ],
        )
        .map_err(|e| format!("insertar tasa {rate}: {e}"))?;
    }
    Ok(())
}

enum Parent {
    Ready(Option<i64>),
    Deferred,
}

fn parent_of(obj: &Map<String, Value>, refs: &Refs) -> Result<Parent, String> {
    if let Some(reference) = obj.get("parent_ref") {
        let name = reference
            .as_str()
            .ok_or_else(|| "parent_ref debe ser texto".to_owned())?;
        return Ok(match refs.get(name) {
            Some(id) => Parent::Ready(Some(*id)),
            None => Parent::Deferred,
        });
    }
    match obj.get("parent_id") {
        None => Ok(Parent::Ready(None)),
        Some(Value::Null) => Ok(Parent::Ready(None)),
        Some(Value::Number(number)) => Ok(Parent::Ready(Some(
            number
                .as_i64()
                .ok_or_else(|| "parent_id debe ser entero".to_owned())?,
        ))),
        Some(Value::Object(map)) => match map.get("$ref").and_then(Value::as_str) {
            Some(name) => Ok(match refs.get(name) {
                Some(id) => Parent::Ready(Some(*id)),
                None => Parent::Deferred,
            }),
            None => Err("parent_id debe ser entero, null o {\"$ref\":...}".to_owned()),
        },
        Some(_) => Err("parent_id debe ser entero, null o {\"$ref\":...}".to_owned()),
    }
}

fn required_id(value: Option<&Value>, refs: &Refs) -> Result<i64, String> {
    let value = value.ok_or_else(|| "falta la referencia".to_owned())?;
    match value {
        Value::Number(number) => number
            .as_i64()
            .ok_or_else(|| "la referencia debe ser entero".to_owned()),
        Value::String(name) => lookup(&Value::String(name.clone()), refs),
        Value::Object(map) => match map.get("$ref") {
            Some(reference) => lookup(reference, refs),
            None => Err("la referencia debe ser {\"$ref\":...}".to_owned()),
        },
        _ => Err("la referencia debe ser entero o {\"$ref\":...}".to_owned()),
    }
}

fn lookup(reference: &Value, refs: &Refs) -> Result<i64, String> {
    let name = reference
        .as_str()
        .ok_or_else(|| "la referencia debe ser texto".to_owned())?;
    refs.get(name)
        .copied()
        .ok_or_else(|| format!("referencia desconocida {name}"))
}

fn register(obj: &Map<String, Value>, id: i64, refs: &mut Refs) -> Result<(), String> {
    if let Some(reference) = obj.get("ref") {
        let name = reference
            .as_str()
            .ok_or_else(|| "ref debe ser texto".to_owned())?;
        if refs.insert(name.to_owned(), id).is_some() {
            return Err(format!("ref duplicada en given: {name}"));
        }
    }
    Ok(())
}

fn array<'a>(given: &'a Map<String, Value>, key: &str) -> Option<&'a Vec<Value>> {
    given.get(key).and_then(Value::as_array)
}

fn text(obj: &Map<String, Value>, key: &str) -> Result<String, String> {
    obj.get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| format!("falta {key} de tipo texto"))
}

fn optional_text<'a>(obj: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    obj.get(key).and_then(Value::as_str)
}

fn bool_int(value: bool) -> i64 {
    i64::from(value)
}
