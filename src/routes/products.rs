//! Endpoints de `/products`.

use std::collections::HashMap;

use axum::{
    Json,
    body::Bytes,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
};

use crate::{
    domain::product,
    error::AppResult,
    json,
    models::{ListView, ProductView},
    state::AppState,
};

#[utoipa::path(
    post,
    path = "/products",
    tag = "products",
    operation_id = "create_product",
    summary = "Crear un producto",
    request_body = serde_json::Value,
    responses(
        (status = 201, description = "Producto creado con métrica e imágenes/variantes", body = ProductView),
        (status = 400, description = "JSON malformado"),
        (status = 409, description = "SKU duplicado"),
        (status = 413, description = "Cuerpo mayor a 1 MiB"),
        (status = 415, description = "Content-Type no JSON"),
        (status = 422, description = "Validación de campos"),
        (status = 503, description = "Tasa USD/CLP ausente o vencida")
    )
)]
pub async fn create(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> AppResult<(StatusCode, Json<ProductView>)> {
    let payload = json::read_json(&headers, &body)?;
    let product = state
        .run_write(move |conn| product::create(conn, &payload))
        .await?;
    Ok((StatusCode::CREATED, Json(product)))
}

#[utoipa::path(
    get,
    path = "/products",
    tag = "products",
    operation_id = "list_products",
    summary = "Listar productos",
    params(
        ("category_id" = Option<i64>, Query, description = "Filtra por categoría"),
        ("limit" = Option<i64>, Query, description = "1–100; por defecto 20"),
        ("offset" = Option<i64>, Query, description = "Desplazamiento; por defecto 0"),
        ("sort" = Option<String>, Query, description = "id, name, sku, created_at o updated_at; prefijo - para descendente")
    ),
    responses(
        (status = 200, description = "Lista paginada", body = serde_json::Value),
        (status = 422, description = "Parámetro de listado inválido")
    )
)]
pub async fn list(
    State(state): State<AppState>,
    Query(params): Query<HashMap<String, String>>,
) -> AppResult<Json<ListView<ProductView>>> {
    let list = state
        .run_read(move |conn| product::list(conn, &params))
        .await?;
    Ok(Json(list))
}

#[utoipa::path(
    get,
    path = "/products/{id}",
    tag = "products",
    operation_id = "get_product",
    summary = "Obtener un producto por id",
    params(("id" = i64, Path, description = "Id del producto")),
    responses(
        (status = 200, description = "Ficha completa", body = ProductView),
        (status = 404, description = "No existe")
    )
)]
pub async fn get(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> AppResult<Json<ProductView>> {
    Ok(Json(
        state.run_read(move |conn| product::get(conn, id)).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/products/by-sku/{sku}",
    tag = "products",
    operation_id = "get_product_by_sku",
    summary = "Obtener un producto por SKU",
    params(("sku" = String, Path, description = "SKU del producto")),
    responses(
        (status = 200, description = "Ficha completa", body = ProductView),
        (status = 404, description = "No existe")
    )
)]
pub async fn get_by_sku(
    State(state): State<AppState>,
    Path(sku): Path<String>,
) -> AppResult<Json<ProductView>> {
    Ok(Json(
        state
            .run_read(move |conn| product::get_by_sku(conn, &sku))
            .await?,
    ))
}

#[utoipa::path(
    patch,
    path = "/products/{id}",
    tag = "products",
    operation_id = "update_product",
    summary = "Actualizar un producto",
    params(("id" = i64, Path, description = "Id del producto")),
    request_body = serde_json::Value,
    responses(
        (status = 200, description = "Producto actualizado", body = ProductView),
        (status = 400, description = "PATCH sin campos"),
        (status = 404, description = "No existe"),
        (status = 409, description = "SKU duplicado"),
        (status = 422, description = "Validación de campos")
    )
)]
pub async fn update(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    body: Bytes,
) -> AppResult<Json<ProductView>> {
    let payload = json::read_json(&headers, &body)?;
    Ok(Json(
        state
            .run_write(move |conn| product::update(conn, id, &payload))
            .await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/products/{id}",
    tag = "products",
    operation_id = "delete_product",
    summary = "Eliminar un producto",
    params(("id" = i64, Path, description = "Id del producto")),
    responses(
        (status = 204, description = "Eliminado con su métrica e imágenes"),
        (status = 404, description = "No existe"),
        (status = 409, description = "Tiene variantes")
    )
)]
pub async fn delete(State(state): State<AppState>, Path(id): Path<i64>) -> AppResult<StatusCode> {
    state
        .run_write(move |conn| product::delete(conn, id))
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
