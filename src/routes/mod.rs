//! Router de la API.

pub mod categories;
pub mod health;
pub mod products;
pub mod variants;

use axum::{Router, routing::get};

use crate::{error::AppError, state::AppState};

/// Construye el router con todas las rutas de la API.
pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(health::health))
        .route(
            "/categories",
            get(categories::list).post(categories::create),
        )
        .route(
            "/categories/{id}",
            get(categories::get)
                .patch(categories::update)
                .delete(categories::delete),
        )
        .route("/categories/{id}/tree", get(categories::tree))
        .route("/products", get(products::list).post(products::create))
        .route("/products/by-sku/{sku}", get(products::get_by_sku))
        .route(
            "/products/{id}",
            get(products::get)
                .patch(products::update)
                .delete(products::delete),
        )
        .route(
            "/products/{id}/variants",
            get(variants::tree).post(variants::create),
        )
        .route(
            "/variants/{id}",
            get(variants::get)
                .patch(variants::update)
                .delete(variants::delete),
        )
        .method_not_allowed_fallback(method_not_allowed)
        .fallback(not_found)
        .with_state(state)
}

async fn method_not_allowed() -> AppError {
    AppError::method_not_allowed()
}

async fn not_found() -> AppError {
    AppError::not_found()
}
