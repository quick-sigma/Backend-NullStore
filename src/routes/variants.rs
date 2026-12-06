//! Endpoints de variantes.

use axum::{
    Json,
    body::Bytes,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
};

use crate::{
    domain::variant,
    error::AppResult,
    json,
    models::{VariantTreeView, VariantView},
    state::AppState,
};

#[utoipa::path(
    post,
    path = "/products/{id}/variants",
    tag = "variants",
    operation_id = "create_variant",
    summary = "Crear una variante (con subvariantes anidadas)",
    params(("id" = i64, Path, description = "Id del producto")),
    request_body = serde_json::Value,
    responses(
        (status = 201, description = "Variante creada", body = VariantView),
        (status = 404, description = "Producto o padre inexistente"),
        (status = 409, description = "SKU duplicado"),
        (status = 422, description = "Validación de campos"),
        (status = 503, description = "Tasa USD/CLP ausente o vencida")
    )
)]
pub async fn create(
    State(state): State<AppState>,
    Path(product_id): Path<i64>,
    headers: HeaderMap,
    body: Bytes,
) -> AppResult<(StatusCode, Json<VariantView>)> {
    let payload = json::read_json(&headers, &body)?;
    let variant = state
        .run_write(move |conn| variant::create(conn, product_id, &payload))
        .await?;
    Ok((StatusCode::CREATED, Json(variant)))
}

#[utoipa::path(
    get,
    path = "/products/{id}/variants",
    tag = "variants",
    operation_id = "variant_tree",
    summary = "Árbol de variantes de un producto",
    params(("id" = i64, Path, description = "Id del producto")),
    responses(
        (status = 200, description = "Árbol ordenado por id", body = VariantTreeView),
        (status = 404, description = "Producto inexistente")
    )
)]
pub async fn tree(
    State(state): State<AppState>,
    Path(product_id): Path<i64>,
) -> AppResult<Json<VariantTreeView>> {
    Ok(Json(
        state
            .run_read(move |conn| variant::tree(conn, product_id))
            .await?,
    ))
}

#[utoipa::path(
    get,
    path = "/variants/{id}",
    tag = "variants",
    operation_id = "get_variant",
    summary = "Obtener una variante con su subárbol",
    params(("id" = i64, Path, description = "Id de la variante")),
    responses(
        (status = 200, description = "Variante standalone", body = VariantView),
        (status = 404, description = "No existe")
    )
)]
pub async fn get(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> AppResult<Json<VariantView>> {
    Ok(Json(
        state.run_read(move |conn| variant::get(conn, id)).await?,
    ))
}

#[utoipa::path(
    patch,
    path = "/variants/{id}",
    tag = "variants",
    operation_id = "update_variant",
    summary = "Actualizar una variante",
    params(("id" = i64, Path, description = "Id de la variante")),
    request_body = serde_json::Value,
    responses(
        (status = 200, description = "Variante actualizada", body = VariantView),
        (status = 400, description = "PATCH sin campos"),
        (status = 404, description = "No existe"),
        (status = 409, description = "SKU duplicado"),
        (status = 422, description = "Validación de campos o ciclo"),
        (status = 503, description = "Tasa USD/CLP ausente o vencida")
    )
)]
pub async fn update(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    body: Bytes,
) -> AppResult<Json<VariantView>> {
    let payload = json::read_json(&headers, &body)?;
    Ok(Json(
        state
            .run_write(move |conn| variant::update(conn, id, &payload))
            .await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/variants/{id}",
    tag = "variants",
    operation_id = "delete_variant",
    summary = "Eliminar una variante hoja",
    params(("id" = i64, Path, description = "Id de la variante")),
    responses(
        (status = 204, description = "Eliminada"),
        (status = 404, description = "No existe"),
        (status = 409, description = "Tiene subvariantes")
    )
)]
pub async fn delete(State(state): State<AppState>, Path(id): Path<i64>) -> AppResult<StatusCode> {
    state
        .run_write(move |conn| variant::delete(conn, id))
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
