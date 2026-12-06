pub mod clock;
pub mod domain;
pub mod error;
pub mod json;
pub mod models;
pub mod payload;
pub mod query;
pub mod routes;
pub mod state;
pub mod validate;

use axum::Router;
use utoipa::{Modify, OpenApi};

/// Construye el router con todas las rutas de la API.
///
/// La base se resuelve desde `DATABASE_URL` (`sqlite://<ruta>`) al construir
/// el router; sin la variable se usa una base SQLite en memoria. Entra en
/// pánico si la configuración es inválida; usa [`try_app`] para manejarlo.
pub fn app() -> Router {
    try_app().unwrap_or_else(|error| panic!("{error}"))
}

/// Igual que [`app`], pero propaga el error de configuración de la base.
pub fn try_app() -> Result<Router, String> {
    Ok(routes::router(state::AppState::try_new()?))
}

/// Elimina la licencia vacía que utoipa agrega por defecto.
struct RemoveEmptyLicense;

impl Modify for RemoveEmptyLicense {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        if openapi
            .info
            .license
            .as_ref()
            .is_some_and(|license| license.name.is_empty())
        {
            openapi.info.license = None;
        }
    }
}

/// Documento OpenAPI que alimenta Swagger UI.
#[derive(OpenApi)]
#[openapi(
    modifiers(&RemoveEmptyLicense),
    info(
        title = "Tienda API",
        version = "0.1.0",
        description = "API backend de la tienda: productos, categorías y variantes."
    ),
    tags(
        (name = "health", description = "Estado del servicio"),
        (name = "categories", description = "Categorías jerárquicas"),
        (name = "products", description = "Productos, imágenes y métricas"),
        (name = "variants", description = "Árbol de variantes")
    ),
    paths(
        routes::health::health,
        routes::categories::create,
        routes::categories::list,
        routes::categories::get,
        routes::categories::tree,
        routes::categories::update,
        routes::categories::delete,
        routes::products::create,
        routes::products::list,
        routes::products::get,
        routes::products::get_by_sku,
        routes::products::update,
        routes::products::delete,
        routes::variants::create,
        routes::variants::tree,
        routes::variants::get,
        routes::variants::update,
        routes::variants::delete
    ),
    components(schemas(
        routes::health::HealthResponse,
        models::ImageView,
        models::VariantView,
        models::ProductView,
        models::CategoryView,
        models::CategoryNode,
        models::CategoryTreeView,
        models::VariantTreeView
    ))
)]
pub struct ApiDoc;
