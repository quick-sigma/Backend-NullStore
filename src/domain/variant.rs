//! Dominio de variantes: árbol anidado, referencias internas, límites,
//! conversión de precio y unicidad global de SKU.

use std::collections::{HashMap, HashSet};

use rusqlite::{Connection, OptionalExtension, params, params_from_iter};
use serde_json::{Value, json};

use crate::{
    clock,
    error::{AppError, AppResult, FieldError},
    models::{VariantTreeView, VariantView},
    payload, validate,
};

/// Campos aceptados en un nodo de variante.
const ALLOWED: [&str; 9] = [
    "sku",
    "barcode",
    "price",
    "currency",
    "attrs",
    "children",
    "ref",
    "parent_ref",
    "parent_id",
];

/// Padre efectivo de un nodo: otro nodo del payload o una fila existente.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParentRef {
    Payload(usize),
    Row(i64),
}

/// Nodo plano del bosque de variantes ya parseado.
#[derive(Debug, Clone)]
pub struct FlatNode {
    pub key: usize,
    pub path: String,
    pub sku: String,
    pub barcode: String,
    pub raw_price: f64,
    pub currency: String,
    pub price_clp: i64,
    pub attrs: Value,
    pub ref_name: Option<String>,
    pub parent_ref: Option<String>,
    pub explicit_parent_id: Option<i64>,
    pub structural_parent: Option<usize>,
    pub children: Vec<usize>,
    pub effective_parent: Option<ParentRef>,
}

/// Bosque parseado: nodos en orden de aparición y raíces estructurales.
#[derive(Debug, Default)]
pub struct ParsedForest {
    pub nodes: Vec<FlatNode>,
    pub roots: Vec<usize>,
}

/// Variante leída de la base.
#[derive(Debug, Clone)]
pub struct DbVariant {
    pub id: i64,
    pub product_id: i64,
    pub parent_id: Option<i64>,
    pub sku: String,
    pub barcode: String,
    pub price: i64,
    pub attrs: Value,
}

/// Exclusión al comprobar unicidad de SKU.
#[derive(Debug, Clone, Copy)]
pub enum SkuExclusion {
    None,
    Product(i64),
    Variant(i64),
}

// ---------------------------------------------------------------------------
// Parseo y validación
// ---------------------------------------------------------------------------

/// Parsea el array `variants` de un alta de producto.
pub fn parse_array(value: &Value, errors: &mut Vec<FieldError>) -> Option<ParsedForest> {
    let Some(items) = value.as_array() else {
        errors.push(FieldError::new(
            "variants",
            "invalid_value",
            "variants debe ser un array",
        ));
        return None;
    };
    if !within_limits(items, "variants", errors) {
        return None;
    }

    let mut forest = ParsedForest::default();
    let mut refs = HashMap::new();
    for (index, item) in items.iter().enumerate() {
        let path = format!("variants[{index}]");
        if let Some(key) = parse_node(item, &path, &mut forest, &mut refs, errors) {
            forest.roots.push(key);
        }
    }
    resolve(&mut forest, &refs, "variants", errors);
    Some(forest)
}

/// Parsea el cuerpo de `POST /products/{id}/variants`: una variante raíz.
pub fn parse_single(value: &Value, errors: &mut Vec<FieldError>) -> ParsedForest {
    let mut forest = ParsedForest::default();
    let mut refs = HashMap::new();
    if !within_limits(std::slice::from_ref(value), "children", errors) {
        return forest;
    }
    if let Some(key) = parse_node(value, "", &mut forest, &mut refs, errors) {
        forest.roots.push(key);
    }
    resolve(&mut forest, &refs, "variants", errors);
    forest
}

fn within_limits(items: &[Value], field: &str, errors: &mut Vec<FieldError>) -> bool {
    let mut count = 0_usize;
    let mut max_level = 0_usize;
    for item in items {
        measure(item, 1, &mut count, &mut max_level);
    }
    if count > 100 {
        errors.push(FieldError::new(
            field,
            "too_many",
            "un producto admite como máximo 100 variantes",
        ));
        return false;
    }
    if max_level > 20 {
        errors.push(FieldError::new(
            field,
            "too_deep",
            "la profundidad máxima de variantes es 20",
        ));
        return false;
    }
    true
}

fn measure(value: &Value, level: usize, count: &mut usize, max_level: &mut usize) {
    *count += 1;
    *max_level = (*max_level).max(level);
    if let Some(children) = value.get("children").and_then(Value::as_array) {
        for child in children {
            measure(child, level + 1, count, max_level);
        }
    }
}

fn parse_node(
    value: &Value,
    path: &str,
    forest: &mut ParsedForest,
    refs: &mut HashMap<String, usize>,
    errors: &mut Vec<FieldError>,
) -> Option<usize> {
    let Some(map) = value.as_object() else {
        errors.push(FieldError::new(
            if path.is_empty() { "$" } else { path },
            "invalid_value",
            "se esperaba un objeto",
        ));
        return None;
    };
    payload::check_fields(map, &ALLOWED, &[], path, errors);

    let sku = required(map, "sku", path, errors, |value, field| {
        validate::sku(value, field)
    })
    .unwrap_or_default();
    let barcode = required(map, "barcode", path, errors, |value, field| {
        validate::barcode(value, field)
    })
    .unwrap_or_default();
    let raw_price = required(map, "price", path, errors, |value, field| {
        validate::price(value, field)
    })
    .unwrap_or(0.0);

    let currency = match map.get("currency") {
        None => "CLP".to_owned(),
        Some(Value::String(currency)) if currency == "CLP" || currency == "USD" => currency.clone(),
        Some(_) => {
            errors.push(FieldError::new(
                payload::path(path, "currency"),
                "invalid_currency",
                "la moneda debe ser CLP o USD",
            ));
            "CLP".to_owned()
        }
    };

    let attrs = match map.get("attrs") {
        None => json!({}),
        Some(value) => match validate::attrs(value, &payload::path(path, "attrs")) {
            Ok(attrs) => attrs,
            Err(error) => {
                errors.push(error);
                json!({})
            }
        },
    };

    let ref_name = match map.get("ref") {
        None => None,
        Some(Value::String(name)) => Some(name.clone()),
        Some(_) => {
            errors.push(FieldError::new(
                payload::path(path, "ref"),
                "invalid_value",
                "ref debe ser texto",
            ));
            None
        }
    };

    let parent_ref = match map.get("parent_ref") {
        None => None,
        Some(Value::String(name)) => Some(name.clone()),
        Some(_) => {
            errors.push(FieldError::new(
                payload::path(path, "parent_ref"),
                "invalid_value",
                "parent_ref debe ser texto",
            ));
            None
        }
    };

    let explicit_parent_id = match map.get("parent_id") {
        None | Some(Value::Null) => None,
        Some(value) => match value.as_i64() {
            Some(id) if id >= 1 => Some(id),
            _ => {
                errors.push(FieldError::new(
                    payload::path(path, "parent_id"),
                    "invalid_value",
                    "parent_id debe ser un entero positivo",
                ));
                None
            }
        },
    };

    let key = forest.nodes.len();
    forest.nodes.push(FlatNode {
        key,
        path: path.to_owned(),
        sku,
        barcode,
        raw_price,
        currency,
        price_clp: 0,
        attrs,
        ref_name: ref_name.clone(),
        parent_ref,
        explicit_parent_id,
        structural_parent: None,
        children: Vec::new(),
        effective_parent: None,
    });

    if let Some(name) = ref_name {
        if let std::collections::hash_map::Entry::Vacant(entry) = refs.entry(name) {
            entry.insert(key);
        } else {
            errors.push(FieldError::new(
                payload::path(path, "ref"),
                "duplicate_ref",
                "ref repetida en el payload",
            ));
        }
    }

    match map.get("children") {
        None => {}
        Some(Value::Array(children)) => {
            for (index, child) in children.iter().enumerate() {
                let child_path = format!(
                    "{}.children[{index}]",
                    if path.is_empty() { "" } else { path }
                );
                let child_path = child_path.trim_start_matches('.').to_owned();
                if let Some(child_key) = parse_node(child, &child_path, forest, refs, errors) {
                    forest.nodes[child_key].structural_parent = Some(key);
                    forest.nodes[key].children.push(child_key);
                }
            }
        }
        Some(_) => errors.push(FieldError::new(
            payload::path(path, "children"),
            "invalid_value",
            "children debe ser un array",
        )),
    }

    Some(key)
}

fn required<T>(
    map: &serde_json::Map<String, Value>,
    key: &str,
    path: &str,
    errors: &mut Vec<FieldError>,
    validate: impl Fn(&Value, &str) -> Result<T, FieldError>,
) -> Option<T> {
    let field = payload::path(path, key);
    match map.get(key) {
        Some(value) => match validate(value, &field) {
            Ok(value) => Some(value),
            Err(error) => {
                errors.push(error);
                None
            }
        },
        None => {
            errors.push(FieldError::new(field, "invalid_value", "campo obligatorio"));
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

fn resolve(
    forest: &mut ParsedForest,
    refs: &HashMap<String, usize>,
    cycle_field: &str,
    errors: &mut Vec<FieldError>,
) {
    for key in 0..forest.nodes.len() {
        let effective = effective_parent(forest, refs, key, errors);
        forest.nodes[key].effective_parent = effective;
    }

    if has_cycle(forest) {
        errors.push(FieldError::new(
            cycle_field,
            "cycle",
            "las referencias de variantes forman un ciclo",
        ));
    }
}

fn effective_parent(
    forest: &ParsedForest,
    refs: &HashMap<String, usize>,
    key: usize,
    errors: &mut Vec<FieldError>,
) -> Option<ParentRef> {
    let node = &forest.nodes[key];
    if let Some(name) = &node.parent_ref {
        return match refs.get(name) {
            Some(&target) => {
                if target == key {
                    errors.push(FieldError::new(
                        payload::path(&node.path, "parent_ref"),
                        "cycle",
                        "una variante no puede ser su propio padre",
                    ));
                }
                Some(ParentRef::Payload(target))
            }
            None => {
                errors.push(FieldError::new(
                    payload::path(&node.path, "parent_ref"),
                    "not_found",
                    "parent_ref no existe en el payload",
                ));
                None
            }
        };
    }
    match node.explicit_parent_id {
        Some(id) => Some(ParentRef::Row(id)),
        None => node.structural_parent.map(ParentRef::Payload),
    }
}

fn has_cycle(forest: &ParsedForest) -> bool {
    for start in 0..forest.nodes.len() {
        let mut seen = HashSet::new();
        let mut current = Some(start);
        while let Some(key) = current {
            if !seen.insert(key) {
                return true;
            }
            current = match forest.nodes[key].effective_parent {
                Some(ParentRef::Payload(parent)) => Some(parent),
                _ => None,
            };
        }
    }
    false
}

/// Comprueba que los `parent_id` explícitos existan y sean del producto.
pub fn validate_explicit_parents(
    conn: &Connection,
    product_id: Option<i64>,
    forest: &ParsedForest,
    errors: &mut Vec<FieldError>,
) {
    for node in &forest.nodes {
        let Some(id) = node.explicit_parent_id else {
            continue;
        };
        let field = payload::path(&node.path, "parent_id");
        match variant_product(conn, id) {
            Ok(Some(owner)) => {
                if product_id != Some(owner) {
                    errors.push(FieldError::new(
                        field,
                        "invalid_parent",
                        "la variante padre pertenece a otro producto",
                    ));
                }
            }
            Ok(None) => errors.push(FieldError::new(
                field,
                "not_found",
                "la variante padre no existe",
            )),
            Err(error) => {
                tracing::error!(%error, "error consultando la variante padre");
                errors.push(FieldError::new(field, "not_found", "no se pudo resolver"));
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Precio y tasa de cambio
// ---------------------------------------------------------------------------

/// Resuelve la tasa USD/CLP vigente si el payload la necesita.
pub fn usd_rate(conn: &Connection, forest: &ParsedForest) -> AppResult<Option<f64>> {
    if !forest.nodes.iter().any(|node| node.currency == "USD") {
        return Ok(None);
    }
    let row: Option<(f64, String)> = conn
        .query_row(
            "SELECT rate, valid_until FROM exchange_rate WHERE base = 'USD' AND quote = 'CLP'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(db_error)?;
    let Some((rate, valid_until)) = row else {
        return Err(AppError::exchange_rate_unavailable());
    };
    let valid = clock::parse_rfc3339(&valid_until).is_some_and(|until| until > clock::now_epoch());
    if !valid || !rate.is_finite() || rate <= 0.0 {
        return Err(AppError::exchange_rate_unavailable());
    }
    Ok(Some(rate))
}

/// Convierte cada nodo a CLP canónico, acumulando errores de precio.
pub fn canonicalize_prices(
    forest: &mut ParsedForest,
    usd_rate: Option<f64>,
    errors: &mut Vec<FieldError>,
) {
    for node in &mut forest.nodes {
        let field = payload::path(&node.path, "price");
        match validate::canonical_price(node.raw_price, &node.currency, usd_rate, &field) {
            Ok(price) => node.price_clp = price,
            Err(error) => errors.push(error),
        }
    }
}

// ---------------------------------------------------------------------------
// Unicidad de SKU (espacio global producto + variante)
// ---------------------------------------------------------------------------

/// ¿El SKU ya está tomado? `exclusion` permite ignorar la fila que se edita.
pub fn sku_conflicts(
    conn: &Connection,
    sku: &str,
    exclusion: SkuExclusion,
) -> rusqlite::Result<bool> {
    let product_taken: bool = match exclusion {
        SkuExclusion::Product(id) => conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM product WHERE sku = ?1 AND id <> ?2)",
            params![sku, id],
            |row| row.get(0),
        )?,
        _ => conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM product WHERE sku = ?1)",
            [sku],
            |row| row.get(0),
        )?,
    };
    if product_taken {
        return Ok(true);
    }
    let variant_taken: bool = match exclusion {
        SkuExclusion::Variant(id) => conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM variant WHERE sku = ?1 AND id <> ?2)",
            params![sku, id],
            |row| row.get(0),
        )?,
        _ => conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM variant WHERE sku = ?1)",
            [sku],
            |row| row.get(0),
        )?,
    };
    Ok(variant_taken)
}

/// Valida SKUs del payload contra duplicados internos, reservados y la base.
pub fn ensure_payload_skus(
    conn: &Connection,
    nodes: &[FlatNode],
    reserved: &[String],
    exclusion: SkuExclusion,
) -> AppResult<()> {
    let mut seen: HashSet<&str> = reserved.iter().map(String::as_str).collect();
    for node in nodes {
        if !seen.insert(&node.sku) {
            return Err(duplicate_sku());
        }
        if sku_conflicts(conn, &node.sku, exclusion).map_err(db_error)? {
            return Err(duplicate_sku());
        }
    }
    Ok(())
}

fn duplicate_sku() -> AppError {
    AppError::conflict("sku", "duplicate_sku", "el sku ya está en uso")
}

// ---------------------------------------------------------------------------
// Inserción del bosque
// ---------------------------------------------------------------------------

/// Orden topológico: padres antes que hijos.
pub fn insertion_order(forest: &ParsedForest) -> Vec<usize> {
    let mut inserted = vec![false; forest.nodes.len()];
    let mut order = Vec::with_capacity(forest.nodes.len());
    while order.len() < forest.nodes.len() {
        let mut progressed = false;
        for key in 0..forest.nodes.len() {
            if inserted[key] {
                continue;
            }
            let ready = match forest.nodes[key].effective_parent {
                Some(ParentRef::Payload(parent)) => inserted[parent],
                _ => true,
            };
            if ready {
                inserted[key] = true;
                order.push(key);
                progressed = true;
            }
        }
        if !progressed {
            break;
        }
    }
    order
}

/// Inserta el bosque dentro de una transacción y devuelve el id de cada nodo.
pub fn insert_forest(
    conn: &Connection,
    product_id: i64,
    forest: &ParsedForest,
) -> rusqlite::Result<Vec<Option<i64>>> {
    let mut ids = vec![None; forest.nodes.len()];
    for key in insertion_order(forest) {
        let node = &forest.nodes[key];
        let parent_id = match node.effective_parent {
            None => None,
            Some(ParentRef::Payload(parent)) => ids[parent],
            Some(ParentRef::Row(id)) => Some(id),
        };
        let attrs = serde_json::to_string(&node.attrs).unwrap_or_else(|_| "{}".to_owned());
        conn.execute(
            "INSERT INTO variant (product_id, parent_id, sku, barcode, price_clp, attrs)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                product_id,
                parent_id,
                node.sku,
                node.barcode,
                node.price_clp,
                attrs
            ],
        )?;
        ids[key] = Some(conn.last_insert_rowid());
    }
    Ok(ids)
}

// ---------------------------------------------------------------------------
// Lectura del árbol
// ---------------------------------------------------------------------------

/// Todas las variantes de un producto, ordenadas por id.
pub fn load_rows(conn: &Connection, product_id: i64) -> rusqlite::Result<Vec<DbVariant>> {
    let mut statement = conn.prepare(
        "SELECT id, product_id, parent_id, sku, barcode, price_clp, attrs
         FROM variant WHERE product_id = ?1 ORDER BY id",
    )?;
    let rows = statement.query_map([product_id], map_row)?;
    rows.collect()
}

/// Variantes de varios productos, agrupadas por `product_id`.
pub fn load_rows_for_products(
    conn: &Connection,
    product_ids: &[i64],
) -> rusqlite::Result<HashMap<i64, Vec<DbVariant>>> {
    if product_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let placeholders = vec!["?"; product_ids.len()].join(",");
    let mut statement = conn.prepare(&format!(
        "SELECT id, product_id, parent_id, sku, barcode, price_clp, attrs
         FROM variant WHERE product_id IN ({placeholders}) ORDER BY id"
    ))?;
    let rows = statement.query_map(params_from_iter(product_ids.iter().copied()), map_row)?;
    let mut grouped: HashMap<i64, Vec<DbVariant>> = HashMap::new();
    for row in rows {
        let row = row?;
        grouped.entry(row.product_id).or_default().push(row);
    }
    Ok(grouped)
}

fn map_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<DbVariant> {
    let id: i64 = row.get(0)?;
    let attrs_text: String = row.get(6)?;
    let attrs = match serde_json::from_str(&attrs_text) {
        Ok(attrs) => attrs,
        Err(error) => {
            tracing::warn!(%error, variant_id = id, "attrs corrupto en la base; se usa {{}}");
            json!({})
        }
    };
    Ok(DbVariant {
        id,
        product_id: row.get(1)?,
        parent_id: row.get(2)?,
        sku: row.get(3)?,
        barcode: row.get(4)?,
        price: row.get(5)?,
        attrs,
    })
}

/// Árbol completo del producto.
pub fn build_full_tree(rows: &[DbVariant], include_product_id: bool) -> Vec<VariantView> {
    let by_parent = children_index(rows);
    let mut visited = HashSet::new();
    by_parent
        .get(&None)
        .map(|indices| {
            indices
                .iter()
                .filter_map(|&index| {
                    build_node(rows, &by_parent, index, include_product_id, &mut visited)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Subárbol desde una variante concreta.
pub fn build_subtree(rows: &[DbVariant], root_id: i64) -> Option<VariantView> {
    let by_parent = children_index(rows);
    let index = rows.iter().position(|row| row.id == root_id)?;
    let mut visited = HashSet::new();
    build_node(rows, &by_parent, index, true, &mut visited)
}

fn children_index(rows: &[DbVariant]) -> HashMap<Option<i64>, Vec<usize>> {
    let mut index: HashMap<Option<i64>, Vec<usize>> = HashMap::new();
    for (position, row) in rows.iter().enumerate() {
        index.entry(row.parent_id).or_default().push(position);
    }
    index
}

fn build_node(
    rows: &[DbVariant],
    by_parent: &HashMap<Option<i64>, Vec<usize>>,
    index: usize,
    include_product_id: bool,
    visited: &mut HashSet<i64>,
) -> Option<VariantView> {
    let row = rows.get(index)?;
    if !visited.insert(row.id) {
        return None;
    }
    let children = by_parent
        .get(&Some(row.id))
        .map(|indices| {
            indices
                .iter()
                .filter_map(|&child| {
                    build_node(rows, by_parent, child, include_product_id, visited)
                })
                .collect()
        })
        .unwrap_or_default();
    visited.remove(&row.id);
    Some(VariantView {
        id: row.id,
        product_id: include_product_id.then_some(row.product_id),
        parent_id: row.parent_id,
        sku: row.sku.clone(),
        barcode: row.barcode.clone(),
        price: row.price,
        attrs: row.attrs.clone(),
        children,
    })
}

// ---------------------------------------------------------------------------
// Endpoints de variantes
// ---------------------------------------------------------------------------

/// `GET /products/{id}/variants`.
pub fn tree(conn: &Connection, product_id: i64) -> AppResult<VariantTreeView> {
    if !product_exists(conn, product_id).map_err(db_error)? {
        return Err(AppError::not_found());
    }
    let rows = load_rows(conn, product_id).map_err(db_error)?;
    Ok(VariantTreeView {
        product_id,
        count: rows.len() as i64,
        variants: build_full_tree(&rows, false),
    })
}

/// `GET /variants/{id}`.
pub fn get(conn: &Connection, id: i64) -> AppResult<VariantView> {
    let owner = variant_product(conn, id)
        .map_err(db_error)?
        .ok_or_else(AppError::not_found)?;
    let rows = load_rows(conn, owner).map_err(db_error)?;
    build_subtree(&rows, id).ok_or_else(AppError::not_found)
}

/// `POST /products/{id}/variants`.
pub fn create(conn: &mut Connection, product_id: i64, body: &Value) -> AppResult<VariantView> {
    if !product_exists(conn, product_id).map_err(db_error)? {
        return Err(AppError::not_found());
    }

    let mut errors = Vec::new();
    let mut forest = parse_single(body, &mut errors);
    if !errors.is_empty() {
        return Err(AppError::validation(errors));
    }

    validate_explicit_parents(conn, Some(product_id), &forest, &mut errors);
    if !errors.is_empty() {
        return Err(AppError::validation(errors));
    }

    let rate = usd_rate(conn, &forest)?;
    canonicalize_prices(&mut forest, rate, &mut errors);
    if !errors.is_empty() {
        return Err(AppError::validation(errors));
    }

    ensure_payload_skus(conn, &forest.nodes, &[], SkuExclusion::None)?;

    let transaction = conn.transaction().map_err(db_error)?;
    let ids = insert_forest(&transaction, product_id, &forest).map_err(constraint_error)?;
    transaction.commit().map_err(db_error)?;

    let root = forest.roots.first().copied();
    let root_id = root
        .and_then(|key| ids.get(key).copied().flatten())
        .ok_or_else(|| AppError::internal("la variante creada no tiene id"))?;
    get(conn, root_id)
}

/// `PATCH /variants/{id}`.
pub fn update(conn: &mut Connection, id: i64, body: &Value) -> AppResult<VariantView> {
    let Some(existing_product) = variant_product(conn, id).map_err(db_error)? else {
        return Err(AppError::not_found());
    };
    let Some(map) = body.as_object() else {
        return Err(AppError::validation(vec![FieldError::new(
            "$",
            "invalid_value",
            "se esperaba un objeto",
        )]));
    };
    if map.is_empty() {
        return Err(AppError::bad_request());
    }

    let mut errors = Vec::new();
    payload::check_fields(
        map,
        &["sku", "barcode", "price", "currency", "attrs", "parent_id"],
        &[],
        "",
        &mut errors,
    );

    let sku = optional(map, "sku", &mut errors, validate::sku);
    let barcode = optional(map, "barcode", &mut errors, validate::barcode);
    let price = optional(map, "price", &mut errors, validate::price);
    let currency = match map.get("currency") {
        None => None,
        Some(Value::String(currency)) if currency == "CLP" || currency == "USD" => {
            Some(currency.clone())
        }
        Some(_) => {
            errors.push(FieldError::new(
                "currency",
                "invalid_currency",
                "la moneda debe ser CLP o USD",
            ));
            None
        }
    };
    let attrs = match map.get("attrs") {
        None => None,
        Some(value) => match validate::attrs(value, "attrs") {
            Ok(attrs) => Some(attrs),
            Err(error) => {
                errors.push(error);
                None
            }
        },
    };
    let parent_update: Option<Option<i64>> = match map.get("parent_id") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(value) => match value.as_i64() {
            Some(parent) if parent >= 1 => Some(Some(parent)),
            _ => {
                errors.push(FieldError::new(
                    "parent_id",
                    "invalid_value",
                    "parent_id debe ser un entero positivo o null",
                ));
                None
            }
        },
    };

    if !errors.is_empty() {
        return Err(AppError::validation(errors));
    }

    if let Some(Some(parent)) = parent_update {
        match variant_product(conn, parent).map_err(db_error)? {
            None => {
                return Err(AppError::validation(vec![FieldError::new(
                    "parent_id",
                    "not_found",
                    "la variante padre no existe",
                )]));
            }
            Some(owner) if owner != existing_product => {
                return Err(AppError::validation(vec![FieldError::new(
                    "parent_id",
                    "invalid_parent",
                    "la variante padre pertenece a otro producto",
                )]));
            }
            Some(_) => {}
        }
        if would_cycle(conn, id, parent).map_err(db_error)? {
            return Err(AppError::validation(vec![FieldError::new(
                "parent_id",
                "cycle",
                "el movimiento formaría un ciclo",
            )]));
        }
    }

    let mut price_clp = None;
    if let Some(price) = price {
        let effective_currency = currency.as_deref().unwrap_or("CLP");
        let rate = if effective_currency == "USD" {
            let rate: Option<f64> = conn
                .query_row(
                    "SELECT rate FROM exchange_rate WHERE base = 'USD' AND quote = 'CLP'",
                    [],
                    |row| row.get(0),
                )
                .optional()
                .map_err(db_error)?;
            let valid_until: Option<String> = conn
                .query_row(
                    "SELECT valid_until FROM exchange_rate WHERE base = 'USD' AND quote = 'CLP'",
                    [],
                    |row| row.get(0),
                )
                .optional()
                .map_err(db_error)?;
            match (rate, valid_until) {
                (Some(rate), Some(until))
                    if clock::parse_rfc3339(&until)
                        .is_some_and(|value| value > clock::now_epoch()) =>
                {
                    Some(rate)
                }
                _ => return Err(AppError::exchange_rate_unavailable()),
            }
        } else {
            None
        };
        price_clp = Some(
            validate::canonical_price(price, effective_currency, rate, "price")
                .map_err(|error| AppError::validation(vec![error]))?,
        );
    }

    if let Some(sku) = &sku
        && sku_conflicts(conn, sku, SkuExclusion::Variant(id)).map_err(db_error)?
    {
        return Err(duplicate_sku());
    }

    let mut sets = Vec::new();
    let mut values: Vec<rusqlite::types::Value> = Vec::new();
    if let Some(sku) = sku {
        sets.push("sku = ?");
        values.push(rusqlite::types::Value::Text(sku));
    }
    if let Some(barcode) = barcode {
        sets.push("barcode = ?");
        values.push(rusqlite::types::Value::Text(barcode));
    }
    if let Some(price) = price_clp {
        sets.push("price_clp = ?");
        values.push(rusqlite::types::Value::Integer(price));
    }
    if let Some(attrs) = attrs {
        sets.push("attrs = ?");
        values.push(rusqlite::types::Value::Text(
            serde_json::to_string(&attrs).unwrap_or_else(|_| "{}".to_owned()),
        ));
    }
    if let Some(parent) = parent_update {
        sets.push("parent_id = ?");
        values.push(parent.map_or(
            rusqlite::types::Value::Null,
            rusqlite::types::Value::Integer,
        ));
    }
    if sets.is_empty() {
        return Err(AppError::bad_request());
    }
    values.push(rusqlite::types::Value::Integer(id));
    conn.execute(
        &format!("UPDATE variant SET {} WHERE id = ?", sets.join(", ")),
        rusqlite::params_from_iter(values),
    )
    .map_err(db_error)?;

    get(conn, id)
}

/// `DELETE /variants/{id}`.
pub fn delete(conn: &Connection, id: i64) -> AppResult<()> {
    if variant_product(conn, id).map_err(db_error)?.is_none() {
        return Err(AppError::not_found());
    }
    let has_children: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM variant WHERE parent_id = ?1)",
            [id],
            |row| row.get(0),
        )
        .map_err(db_error)?;
    if has_children {
        return Err(AppError::conflict(
            "id",
            "has_children",
            "la variante tiene subvariantes",
        ));
    }
    conn.execute("DELETE FROM variant WHERE id = ?1", [id])
        .map_err(db_error)?;
    Ok(())
}

pub fn product_exists(conn: &Connection, product_id: i64) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM product WHERE id = ?1)",
        [product_id],
        |row| row.get(0),
    )
}

fn variant_product(conn: &Connection, id: i64) -> rusqlite::Result<Option<i64>> {
    conn.query_row(
        "SELECT product_id FROM variant WHERE id = ?1",
        [id],
        |row| row.get(0),
    )
    .optional()
}

fn would_cycle(conn: &Connection, id: i64, parent: i64) -> rusqlite::Result<bool> {
    let mut current = Some(parent);
    let mut steps = 0_usize;
    while let Some(node) = current {
        if node == id {
            return Ok(true);
        }
        steps += 1;
        if steps > 1_000_000 {
            return Ok(true);
        }
        current = conn
            .query_row(
                "SELECT parent_id FROM variant WHERE id = ?1",
                [node],
                |row| row.get::<_, Option<i64>>(0),
            )
            .optional()?
            .flatten();
    }
    Ok(false)
}

pub fn db_error(error: rusqlite::Error) -> AppError {
    tracing::error!(%error, "error de base de datos en variantes");
    AppError::internal("error de base de datos en variantes")
}

fn constraint_error(error: rusqlite::Error) -> AppError {
    if let rusqlite::Error::SqliteFailure(failure, _) = &error
        && failure.code == rusqlite::ErrorCode::ConstraintViolation
    {
        return duplicate_sku();
    }
    db_error(error)
}
