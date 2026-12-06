//! Factories de dominio de prueba.
//!
//! Generan cuerpos de petición válidos y variantes inválidas sin pasar por la
//! API. El golden JSON es estático; estas factories se usan sobre todo en
//! \`tests/concurrency.rs\` y al sembrar escenarios complejos.

use serde_json::{Map, Value, json};

/// EAN-13 con checksum correcto (GS1).
pub const VALID_BARCODE: &str = "4006381333931";
/// EAN-13 con checksum incorrecto.
pub const INVALID_BARCODE: &str = "7500000000001";

/// Tasa fija USD→CLP que usan los casos.
pub const USD_CLP_RATE: f64 = 950.0;
/// Técnico máximo de precio canónico en CLP.
pub const MAX_PRICE_CLP: i64 = 999_999_999;

/// Categoría de prueba.
#[derive(Debug, Clone)]
pub struct CategoryFactory {
    pub name: String,
    pub slug: Option<String>,
    pub parent_id: Option<i64>,
    pub parent_ref: Option<String>,
}

impl CategoryFactory {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            slug: None,
            parent_id: None,
            parent_ref: None,
        }
    }

    pub fn with_slug(mut self, slug: &str) -> Self {
        self.slug = Some(slug.to_owned());
        self
    }

    pub fn with_parent_id(mut self, parent_id: i64) -> Self {
        self.parent_id = Some(parent_id);
        self
    }

    pub fn with_parent_ref(mut self, reference: &str) -> Self {
        self.parent_ref = Some(reference.to_owned());
        self
    }

    /// Cuerpo de \`POST /categories\` (el slug lo genera el servidor si se omite).
    pub fn body(&self) -> Value {
        let mut map = Map::new();
        map.insert("name".into(), json!(self.name));
        if let Some(slug) = &self.slug {
            map.insert("slug".into(), json!(slug));
        }
        if let Some(parent_id) = self.parent_id {
            map.insert("parent_id".into(), json!(parent_id));
        }
        Value::Object(map)
    }

    /// Fixture de \`given\` con referencia simbólica.
    pub fn given(&self, reference: &str) -> Value {
        let mut map = Map::new();
        map.insert("ref".into(), json!(reference));
        map.insert("name".into(), json!(self.name));
        map.insert(
            "slug".into(),
            json!(self.slug.clone().unwrap_or_else(|| slugify(&self.name))),
        );
        if let Some(parent_ref) = &self.parent_ref {
            map.insert("parent_ref".into(), json!(parent_ref));
        }
        if let Some(parent_id) = self.parent_id {
            map.insert("parent_id".into(), json!(parent_id));
        }
        Value::Object(map)
    }

    /// Nombre vacío: borde de \`invalid_length\`.
    pub fn empty_name() -> Self {
        Self::new("")
    }
}

/// Imagen de producto (por URL).
#[derive(Debug, Clone)]
pub struct ImageFactory {
    pub url: String,
    pub alt: String,
    pub position: i64,
    pub is_primary: bool,
}

impl ImageFactory {
    pub fn new(url: &str) -> Self {
        Self {
            url: url.to_owned(),
            alt: String::new(),
            position: 0,
            is_primary: true,
        }
    }

    pub fn with_alt(mut self, alt: &str) -> Self {
        self.alt = alt.to_owned();
        self
    }

    pub fn with_position(mut self, position: i64) -> Self {
        self.position = position;
        self
    }

    pub fn primary(mut self, primary: bool) -> Self {
        self.is_primary = primary;
        self
    }

    pub fn body(&self) -> Value {
        json!({
            "url": self.url,
            "alt": self.alt,
            "position": self.position,
            "is_primary": self.is_primary,
        })
    }

    /// URL no http(s): debe rechazarse.
    pub fn javascript() -> Self {
        Self::new("javascript:alert(1)")
    }
}

/// Variante de producto.
#[derive(Debug, Clone)]
pub struct VariantFactory {
    pub sku: String,
    pub barcode: String,
    pub price: i64,
    pub currency: String,
    pub attrs: Value,
    pub parent_id: Option<i64>,
    pub children: Vec<Value>,
}

impl VariantFactory {
    pub fn new(sku: &str) -> Self {
        Self {
            sku: sku.to_owned(),
            barcode: VALID_BARCODE.to_owned(),
            price: 1_000,
            currency: "CLP".to_owned(),
            attrs: json!({}),
            parent_id: None,
            children: Vec::new(),
        }
    }

    pub fn with_price(mut self, price_clp: i64) -> Self {
        self.price = price_clp;
        self
    }

    pub fn with_currency(mut self, currency: &str) -> Self {
        self.currency = currency.to_owned();
        self
    }

    pub fn with_attrs(mut self, attrs: Value) -> Self {
        self.attrs = attrs;
        self
    }

    pub fn with_parent_id(mut self, parent_id: i64) -> Self {
        self.parent_id = Some(parent_id);
        self
    }

    pub fn with_child(mut self, child: Value) -> Self {
        self.children.push(child);
        self
    }

    /// Cuerpo de \`POST /products/{id}/variants\`.
    pub fn body(&self) -> Value {
        let mut map = Map::new();
        map.insert("sku".into(), json!(self.sku));
        map.insert("barcode".into(), json!(self.barcode));
        map.insert("price".into(), json!(self.price));
        map.insert("currency".into(), json!(self.currency));
        map.insert("attrs".into(), self.attrs.clone());
        if let Some(parent_id) = self.parent_id {
            map.insert("parent_id".into(), json!(parent_id));
        }
        if !self.children.is_empty() {
            map.insert("children".into(), Value::Array(self.children.clone()));
        }
        Value::Object(map)
    }

    /// Variante anidada dentro de \`POST /products\`.
    pub fn nested(&self, reference: Option<&str>) -> Value {
        let mut map = match self.body() {
            Value::Object(map) => map,
            _ => Map::new(),
        };
        if let Some(reference) = reference {
            map.insert("ref".into(), json!(reference));
        }
        Value::Object(map)
    }

    /// Fixture de \`given\` (precio ya canónico en CLP).
    pub fn given(&self, product_ref: &str) -> Value {
        let mut map = Map::new();
        map.insert("product_ref".into(), json!(product_ref));
        map.insert("sku".into(), json!(self.sku));
        map.insert("barcode".into(), json!(self.barcode));
        map.insert("price_clp".into(), json!(self.price));
        map.insert("attrs".into(), self.attrs.clone());
        if let Some(parent_id) = self.parent_id {
            map.insert("parent_id".into(), json!(parent_id));
        }
        Value::Object(map)
    }
}

/// Producto de prueba.
#[derive(Debug, Clone)]
pub struct ProductFactory {
    pub name: String,
    pub sku: String,
    pub barcode: String,
    pub brand: String,
    pub status: String,
    pub description_md: Option<String>,
    pub category_id: Option<i64>,
    pub category_ref: Option<String>,
    pub images: Vec<Value>,
    pub variants: Vec<Value>,
}

impl ProductFactory {
    pub fn valid(category_id: i64) -> Self {
        Self {
            name: "Producto de prueba".to_owned(),
            sku: "NS-000001".to_owned(),
            barcode: VALID_BARCODE.to_owned(),
            brand: "Nullstore".to_owned(),
            status: "draft".to_owned(),
            description_md: None,
            category_id: Some(category_id),
            category_ref: None,
            images: Vec::new(),
            variants: Vec::new(),
        }
    }

    pub fn valid_for_ref(category_ref: &str) -> Self {
        let mut product = Self::valid(0);
        product.category_id = None;
        product.category_ref = Some(category_ref.to_owned());
        product
    }

    pub fn with_name(mut self, name: &str) -> Self {
        self.name = name.to_owned();
        self
    }

    pub fn with_sku(mut self, sku: &str) -> Self {
        self.sku = sku.to_owned();
        self
    }

    pub fn with_barcode(mut self, barcode: &str) -> Self {
        self.barcode = barcode.to_owned();
        self
    }

    pub fn with_status(mut self, status: &str) -> Self {
        self.status = status.to_owned();
        self
    }

    pub fn with_description(mut self, description: &str) -> Self {
        self.description_md = Some(description.to_owned());
        self
    }

    pub fn with_image(mut self, image: Value) -> Self {
        self.images.push(image);
        self
    }

    pub fn with_variant(mut self, variant: Value) -> Self {
        self.variants.push(variant);
        self
    }

    /// Cuerpo de \`POST /products\`.
    pub fn body(&self) -> Value {
        let mut map = Map::new();
        map.insert("name".into(), json!(self.name));
        map.insert("sku".into(), json!(self.sku));
        map.insert("barcode".into(), json!(self.barcode));
        map.insert("brand".into(), json!(self.brand));
        map.insert("status".into(), json!(self.status));
        if let Some(description) = &self.description_md {
            map.insert("description_md".into(), json!(description));
        }
        if let Some(category_id) = self.category_id {
            map.insert("category_id".into(), json!(category_id));
        } else if let Some(reference) = &self.category_ref {
            map.insert("category_id".into(), json!({ "$ref": reference }));
        }
        if !self.images.is_empty() {
            map.insert("images".into(), Value::Array(self.images.clone()));
        }
        if !self.variants.is_empty() {
            map.insert("variants".into(), Value::Array(self.variants.clone()));
        }
        Value::Object(map)
    }

    /// Fixture de \`given\`.
    pub fn given(&self, reference: &str) -> Value {
        let mut map = Map::new();
        map.insert("ref".into(), json!(reference));
        map.insert("name".into(), json!(self.name));
        map.insert("sku".into(), json!(self.sku));
        map.insert("barcode".into(), json!(self.barcode));
        map.insert("brand".into(), json!(self.brand));
        map.insert("status".into(), json!(self.status));
        if let Some(description) = &self.description_md {
            map.insert("description_md".into(), json!(description));
        }
        if let Some(category_id) = self.category_id {
            map.insert("category_id".into(), json!(category_id));
        } else if let Some(reference) = &self.category_ref {
            map.insert("category_id".into(), json!({ "$ref": reference }));
        }
        if !self.images.is_empty() {
            map.insert("images".into(), Value::Array(self.images.clone()));
        }
        if !self.variants.is_empty() {
            map.insert("variants".into(), Value::Array(self.variants.clone()));
        }
        Value::Object(map)
    }
}

/// Métrica 1:1 de un producto.
#[derive(Debug, Clone)]
pub struct MetricFactory {
    pub product_ref: String,
    pub views: i64,
    pub add_to_cart: i64,
    pub purchases: i64,
    pub rating_avg: f64,
    pub rating_count: i64,
}

impl MetricFactory {
    pub fn new(product_ref: &str) -> Self {
        Self {
            product_ref: product_ref.to_owned(),
            views: 0,
            add_to_cart: 0,
            purchases: 0,
            rating_avg: 0.0,
            rating_count: 0,
        }
    }

    pub fn with_views(mut self, views: i64) -> Self {
        self.views = views;
        self
    }

    pub fn given(&self) -> Value {
        json!({
            "product_ref": self.product_ref,
            "views": self.views,
            "add_to_cart": self.add_to_cart,
            "purchases": self.purchases,
            "rating_avg": self.rating_avg,
            "rating_count": self.rating_count,
        })
    }
}

/// Slug de conveniencia para fixtures; el servidor tiene su propia regla.
fn slugify(value: &str) -> String {
    let mut slug = String::new();
    for character in value.to_lowercase().chars() {
        if character.is_ascii_alphanumeric() {
            slug.push(character);
        } else if !slug.ends_with('-') && !slug.is_empty() {
            slug.push('-');
        }
    }
    slug.trim_end_matches('-').to_owned()
}
