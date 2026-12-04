pub mod routes;

use axum::{Router, routing::get};
use utoipa::{Modify, OpenApi};

/// Construye el router con todas las rutas de la API.
pub fn app() -> Router {
    Router::new().route("/health", get(routes::health::health))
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
        description = "API backend de la tienda."
    ),
    tags(
        (name = "health", description = "Estado del servicio")
    ),
    paths(routes::health::health),
    components(schemas(routes::health::HealthResponse))
)]
pub struct ApiDoc;
