//! Endpoints de `/categories`.

use std::collections::HashMap;

use axum::{
    Json,
    body::Bytes,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
};

use crate::{
    domain::category,
    error::AppResult,
    json,
    models::{CategoryTreeView, CategoryView, ListView},
    state::AppState,
};

#[utoipa::path(
    post,
    path = "/categories",
    tag = "categories",
    operation_id = "create_category",
    summary = "Crear una categoría",
    request_body = serde_json::Value,
    responses(
        (status = 201, description = "Categoría creada", body = CategoryView),
        (status = 400, description = "Petición inválida"),
        (status = 413, description = "Cuerpo mayor a 1 MiB"),
        (status = 415, description = "Content-Type no JSON"),
        (status = 422, description = "Validación de campos")
    )
)]
pub async fn create(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> AppResult<(StatusCode, Json<CategoryView>)> {
    let payload = json::read_json(&headers, &body)?;
    let category = state
        .run_write(move |conn| category::create(conn, &payload))
        .await?;
    Ok((StatusCode::CREATED, Json(category)))
}

#[utoipa::path(
    get,
    path = "/categories",
    tag = "categories",
    operation_id = "list_categories",
    summary = "Listar categorías",
    params(
        ("parent_id" = Option<i64>, Query, description = "Filtra por categoría padre"),
        ("limit" = Option<i64>, Query, description = "1–100; por defecto 20"),
        ("offset" = Option<i64>, Query, description = "Desplazamiento; por defecto 0"),
        ("sort" = Option<String>, Query, description = "id o name; prefijo - para descendente")
    ),
    responses(
        (status = 200, description = "Lista paginada", body = serde_json::Value),
        (status = 422, description = "Parámetro de listado inválido")
    )
)]
pub async fn list(
    State(state): State<AppState>,
    Query(params): Query<HashMap<String, String>>,
) -> AppResult<Json<ListView<CategoryView>>> {
    let list = state
        .run_read(move |conn| category::list(conn, &params))
        .await?;
    Ok(Json(list))
}

#[utoipa::path(
    get,
    path = "/categories/{id}",
    tag = "categories",
    operation_id = "get_category",
    summary = "Obtener una categoría",
    params(("id" = i64, Path, description = "Id de la categoría")),
    responses(
        (status = 200, description = "Categoría", body = CategoryView),
        (status = 404, description = "No existe")
    )
)]
pub async fn get(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> AppResult<Json<CategoryView>> {
    Ok(Json(
        state.run_read(move |conn| category::get(conn, id)).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/categories/{id}/tree",
    tag = "categories",
    operation_id = "category_tree",
    summary = "Subárbol de una categoría",
    params(("id" = i64, Path, description = "Id de la raíz")),
    responses(
        (status = 200, description = "Árbol con profundidad por nodo", body = CategoryTreeView),
        (status = 404, description = "No existe")
    )
)]
pub async fn tree(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> AppResult<Json<CategoryTreeView>> {
    Ok(Json(
        state.run_read(move |conn| category::tree(conn, id)).await?,
    ))
}

#[utoipa::path(
    patch,
    path = "/categories/{id}",
    tag = "categories",
    operation_id = "update_category",
    summary = "Actualizar una categoría",
    params(("id" = i64, Path, description = "Id de la categoría")),
    request_body = serde_json::Value,
    responses(
        (status = 200, description = "Categoría actualizada", body = CategoryView),
        (status = 400, description = "PATCH sin campos"),
        (status = 404, description = "No existe"),
        (status = 422, description = "Validación de campos o ciclo")
    )
)]
pub async fn update(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    body: Bytes,
) -> AppResult<Json<CategoryView>> {
    let payload = json::read_json(&headers, &body)?;
    Ok(Json(
        state
            .run_write(move |conn| category::update(conn, id, &payload))
            .await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/categories/{id}",
    tag = "categories",
    operation_id = "delete_category",
    summary = "Eliminar una categoría",
    params(("id" = i64, Path, description = "Id de la categoría")),
    responses(
        (status = 204, description = "Eliminada"),
        (status = 404, description = "No existe"),
        (status = 409, description = "Tiene subcategorías o productos")
    )
)]
pub async fn delete(State(state): State<AppState>, Path(id): Path<i64>) -> AppResult<StatusCode> {
    state
        .run_write(move |conn| category::delete(conn, id))
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
