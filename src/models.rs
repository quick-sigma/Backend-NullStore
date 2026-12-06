//! Formas de respuesta del contrato.

use serde::Serialize;
use serde_json::Value;
use utoipa::ToSchema;

/// Imagen de producto.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ImageView {
    pub id: i64,
    pub url: String,
    pub alt: String,
    pub position: i64,
    pub is_primary: bool,
}

/// Nodo del árbol de variantes. `product_id` solo viaja en la variante
/// standalone; dentro de la ficha del producto se omite.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct VariantView {
    pub id: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub product_id: Option<i64>,
    pub parent_id: Option<i64>,
    pub sku: String,
    pub barcode: String,
    pub price: i64,
    #[schema(value_type = Object)]
    pub attrs: Value,
    #[schema(no_recursion)]
    pub children: Vec<VariantView>,
}

/// Ficha completa de producto.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ProductView {
    pub id: i64,
    pub name: String,
    pub description_md: String,
    pub sku: String,
    pub barcode: String,
    pub brand: String,
    pub status: String,
    pub category_id: i64,
    pub created_at: String,
    pub updated_at: String,
    pub images: Vec<ImageView>,
    pub variants: Vec<VariantView>,
}

/// Categoría.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct CategoryView {
    pub id: i64,
    pub parent_id: Option<i64>,
    pub name: String,
    pub slug: String,
}

/// Nodo del árbol de categorías.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct CategoryNode {
    pub id: i64,
    pub parent_id: Option<i64>,
    pub name: String,
    pub slug: String,
    pub depth: i64,
}

/// Árbol de categorías desde una raíz.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct CategoryTreeView {
    pub root_id: i64,
    pub count: i64,
    pub nodes: Vec<CategoryNode>,
}

/// Árbol de variantes de un producto.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct VariantTreeView {
    pub product_id: i64,
    pub count: i64,
    pub variants: Vec<VariantView>,
}

/// Lista paginada.
#[derive(Debug, Clone, Serialize)]
pub struct ListView<T> {
    pub items: Vec<T>,
    pub total: i64,
    pub limit: i64,
    pub offset: i64,
}
