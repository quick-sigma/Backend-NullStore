//! Dominio de categorías: CRUD, slug derivado, ciclos y árbol.

use std::collections::HashMap;

use rusqlite::{Connection, OptionalExtension, params, params_from_iter, types::Value as SqlValue};
use serde_json::Value;

use crate::{
    error::{AppError, AppResult, FieldError},
    models::{CategoryNode, CategoryTreeView, CategoryView, ListView},
    payload, query, validate,
};

/// Crea una categoría; el slug se deriva del nombre si no se envía.
pub fn create(conn: &Connection, body: &Value) -> AppResult<CategoryView> {
    let Some(map) = body.as_object() else {
        return Err(validation_single(
            "$",
            "invalid_value",
            "se esperaba un objeto",
        ));
    };
    let mut errors = Vec::new();
    payload::check_fields(map, &["name", "parent_id", "slug"], &[], "", &mut errors);

    let name = match map.get("name") {
        Some(value) => match validate::name(value, "name") {
            Ok(name) => Some(name),
            Err(error) => {
                errors.push(error);
                None
            }
        },
        None => {
            errors.push(FieldError::new(
                "name",
                "invalid_length",
                "name es obligatorio",
            ));
            None
        }
    };

    let parent_id = match map.get("parent_id") {
        None | Some(Value::Null) => None,
        Some(value) => match value.as_i64() {
            Some(id) if id >= 1 => Some(id),
            _ => {
                errors.push(FieldError::new(
                    "parent_id",
                    "invalid_value",
                    "parent_id debe ser un entero positivo",
                ));
                None
            }
        },
    };

    let explicit_slug = match map.get("slug") {
        None => None,
        Some(Value::String(slug)) if !slug.is_empty() => Some(slug.clone()),
        Some(_) => {
            errors.push(FieldError::new(
                "slug",
                "invalid_value",
                "slug debe ser texto no vacío",
            ));
            None
        }
    };

    if !errors.is_empty() {
        return Err(AppError::validation(errors));
    }
    let Some(name) = name else {
        return Err(validation_single(
            "name",
            "invalid_length",
            "name es obligatorio",
        ));
    };

    if let Some(parent_id) = parent_id
        && !exists(conn, parent_id)?
    {
        return Err(validation_single(
            "parent_id",
            "not_found",
            "la categoría padre no existe",
        ));
    }

    let base = explicit_slug.unwrap_or_else(|| validate::slugify(&name));
    if base.is_empty() {
        return Err(validation_single(
            "name",
            "slug_underivable",
            "el nombre no permite derivar un slug",
        ));
    }
    let slug = unique_slug(conn, &base)?;

    conn.execute(
        "INSERT INTO category (parent_id, name, slug) VALUES (?1, ?2, ?3)",
        params![parent_id, name, slug],
    )
    .map_err(map_db)?;
    let id = conn.last_insert_rowid();
    Ok(CategoryView {
        id,
        parent_id,
        name,
        slug,
    })
}

/// Listado paginado, opcionalmente filtrado por `parent_id`.
pub fn list(
    conn: &Connection,
    params: &HashMap<String, String>,
) -> AppResult<ListView<CategoryView>> {
    let list = query::parse(params, &["id", "name"])?;
    let parent_id = query::optional_id(params, "parent_id")?;

    let total: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM category WHERE (?1 IS NULL OR parent_id = ?1)",
            params![parent_id],
            |row| row.get(0),
        )
        .map_err(map_db)?;

    let order = query::order_by(&list.sort);
    let sql = format!(
        "SELECT id, parent_id, name, slug FROM category
         WHERE (?1 IS NULL OR parent_id = ?1)
         ORDER BY {order} LIMIT ?2 OFFSET ?3"
    );
    let mut statement = conn.prepare(&sql).map_err(map_db)?;
    let rows = statement
        .query_map(params![parent_id, list.limit, list.offset], |row| {
            Ok(CategoryView {
                id: row.get(0)?,
                parent_id: row.get(1)?,
                name: row.get(2)?,
                slug: row.get(3)?,
            })
        })
        .map_err(map_db)?;
    let items = rows.collect::<Result<Vec<_>, _>>().map_err(map_db)?;

    Ok(ListView {
        items,
        total,
        limit: list.limit,
        offset: list.offset,
    })
}

/// Categoría por id.
pub fn get(conn: &Connection, id: i64) -> AppResult<CategoryView> {
    conn.query_row(
        "SELECT id, parent_id, name, slug FROM category WHERE id = ?1",
        [id],
        |row| {
            Ok(CategoryView {
                id: row.get(0)?,
                parent_id: row.get(1)?,
                name: row.get(2)?,
                slug: row.get(3)?,
            })
        },
    )
    .optional()
    .map_err(map_db)?
    .ok_or_else(AppError::not_found)
}

/// Árbol completo desde una raíz, con profundidad por nodo.
pub fn tree(conn: &Connection, id: i64) -> AppResult<CategoryTreeView> {
    if !exists(conn, id)? {
        return Err(AppError::not_found());
    }
    let mut statement = conn
        .prepare(
            "WITH RECURSIVE tree(id, parent_id, name, slug, depth) AS (
                 SELECT id, parent_id, name, slug, 0 FROM category WHERE id = ?1
                 UNION ALL
                 SELECT c.id, c.parent_id, c.name, c.slug, t.depth + 1
                 FROM category c JOIN tree t ON c.parent_id = t.id
             )
             SELECT id, parent_id, name, slug, depth FROM tree ORDER BY depth, id",
        )
        .map_err(map_db)?;
    let nodes = statement
        .query_map([id], |row| {
            Ok(CategoryNode {
                id: row.get(0)?,
                parent_id: row.get(1)?,
                name: row.get(2)?,
                slug: row.get(3)?,
                depth: row.get(4)?,
            })
        })
        .map_err(map_db)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(map_db)?;

    Ok(CategoryTreeView {
        root_id: id,
        count: nodes.len() as i64,
        nodes,
    })
}

/// PATCH parcial: nombre y/o padre. El slug es inmutable.
pub fn update(conn: &Connection, id: i64, body: &Value) -> AppResult<CategoryView> {
    if !exists(conn, id)? {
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
    payload::check_fields(
        map,
        &["name", "parent_id"],
        &["slug", "id"],
        "",
        &mut errors,
    );

    let name = match map.get("name") {
        None => None,
        Some(value) => match validate::name(value, "name") {
            Ok(name) => Some(name),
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
        if !exists(conn, parent)? {
            return Err(validation_single(
                "parent_id",
                "not_found",
                "la categoría padre no existe",
            ));
        }
        if would_cycle(conn, id, parent)? {
            return Err(validation_single(
                "parent_id",
                "cycle",
                "el movimiento formaría un ciclo",
            ));
        }
    }

    let mut sets = Vec::new();
    let mut values: Vec<SqlValue> = Vec::new();
    if let Some(name) = name {
        sets.push("name = ?");
        values.push(SqlValue::Text(name));
    }
    if let Some(parent) = parent_update {
        sets.push("parent_id = ?");
        values.push(parent.map_or(SqlValue::Null, SqlValue::Integer));
    }
    if sets.is_empty() {
        return Err(AppError::bad_request());
    }
    values.push(SqlValue::Integer(id));
    conn.execute(
        &format!("UPDATE category SET {} WHERE id = ?", sets.join(", ")),
        params_from_iter(values),
    )
    .map_err(map_db)?;

    get(conn, id)
}

/// DELETE: 404 si no existe, 409 si tiene hijas o productos.
pub fn delete(conn: &Connection, id: i64) -> AppResult<()> {
    if !exists(conn, id)? {
        return Err(AppError::not_found());
    }
    let has_children: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM category WHERE parent_id = ?1)",
            [id],
            |row| row.get(0),
        )
        .map_err(map_db)?;
    if has_children {
        return Err(AppError::conflict(
            "id",
            "has_children",
            "la categoría tiene subcategorías",
        ));
    }
    let has_products: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM product WHERE category_id = ?1)",
            [id],
            |row| row.get(0),
        )
        .map_err(map_db)?;
    if has_products {
        return Err(AppError::conflict(
            "id",
            "has_products",
            "la categoría tiene productos",
        ));
    }
    conn.execute("DELETE FROM category WHERE id = ?1", [id])
        .map_err(map_db)?;
    Ok(())
}

fn exists(conn: &Connection, id: i64) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM category WHERE id = ?1)",
        [id],
        |row| row.get(0),
    )
}

fn unique_slug(conn: &Connection, base: &str) -> rusqlite::Result<String> {
    let mut candidate = base.to_owned();
    let mut suffix = 1_u32;
    loop {
        let taken: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM category WHERE slug = ?1)",
            [&candidate],
            |row| row.get(0),
        )?;
        if !taken {
            return Ok(candidate);
        }
        suffix += 1;
        candidate = format!("{base}-{suffix}");
    }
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
                "SELECT parent_id FROM category WHERE id = ?1",
                [node],
                |row| row.get::<_, Option<i64>>(0),
            )
            .optional()?
            .flatten();
    }
    Ok(false)
}

fn validation_single(field: &str, code: &str, message: &str) -> AppError {
    AppError::validation(vec![FieldError::new(field, code, message)])
}

fn map_db(error: rusqlite::Error) -> AppError {
    tracing::error!(%error, "error de base de datos en categorías");
    AppError::internal("error de base de datos en categorías")
}
