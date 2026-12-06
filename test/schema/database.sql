-- Esquema fixture del golden set de Nullstore.
--
-- El harness aplica este archivo en una base SQLite temporal por caso antes de
-- sembrar con `given` y ejecutar la petición contra la API. Es el contrato
-- observable de la persistencia: columnas, nombres y tablas que los casos
-- `expect.db` / `expect.db_rows` asumen.
--
-- La aplicación debe tolerar un esquema ya creado (usar IF NOT EXISTS en sus
-- migraciones o no migrar al arrancar) porque el harness crea la base.
--
-- Nota de invariantes:
--   * La unicidad de SKU es global producto+variante. SQLite solo puede
--     imponerla por tabla; el cruce (P07) lo valida la aplicación.
--   * barcode NO es único (puede repetirse, V09a).
--   * Jerarquías sin ciclos: no se impone en la BD, la aplicación valida.
--   * La moneda canónica es CLP: variant.price_clp es un entero en pesos.
--     La tasa USD/CLP vive en exchange_rate y expira con valid_until.

PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS category (
  id        INTEGER PRIMARY KEY AUTOINCREMENT,
  parent_id INTEGER REFERENCES category(id),
  name      TEXT NOT NULL,
  slug      TEXT NOT NULL UNIQUE
);
CREATE INDEX IF NOT EXISTS idx_category_parent ON category(parent_id);

CREATE TABLE IF NOT EXISTS product (
  id             INTEGER PRIMARY KEY AUTOINCREMENT,
  name           TEXT NOT NULL,
  description_md TEXT NOT NULL DEFAULT '',
  sku            TEXT NOT NULL UNIQUE,
  barcode        TEXT NOT NULL,
  brand          TEXT NOT NULL,
  status         TEXT NOT NULL,
  category_id    INTEGER NOT NULL REFERENCES category(id),
  created_at     TEXT NOT NULL,
  updated_at     TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_product_category ON product(category_id);

CREATE TABLE IF NOT EXISTS product_image (
  id         INTEGER PRIMARY KEY AUTOINCREMENT,
  product_id INTEGER NOT NULL REFERENCES product(id),
  url        TEXT NOT NULL,
  alt        TEXT NOT NULL DEFAULT '',
  position   INTEGER NOT NULL,
  is_primary INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS idx_image_product ON product_image(product_id);

CREATE TABLE IF NOT EXISTS variant (
  id         INTEGER PRIMARY KEY AUTOINCREMENT,
  product_id INTEGER NOT NULL REFERENCES product(id),
  parent_id  INTEGER REFERENCES variant(id),
  sku        TEXT NOT NULL UNIQUE,
  barcode    TEXT NOT NULL,
  price_clp  INTEGER NOT NULL,
  attrs      TEXT NOT NULL DEFAULT '{}'
);
CREATE INDEX IF NOT EXISTS idx_variant_product ON variant(product_id);
CREATE INDEX IF NOT EXISTS idx_variant_parent ON variant(parent_id);

CREATE TABLE IF NOT EXISTS product_metric (
  product_id   INTEGER PRIMARY KEY REFERENCES product(id),
  views        INTEGER NOT NULL DEFAULT 0,
  add_to_cart  INTEGER NOT NULL DEFAULT 0,
  purchases    INTEGER NOT NULL DEFAULT 0,
  rating_avg   REAL NOT NULL DEFAULT 0,
  rating_count INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS exchange_rate (
  base        TEXT NOT NULL,
  quote       TEXT NOT NULL,
  rate        REAL NOT NULL,
  fetched_at  TEXT NOT NULL,
  valid_until TEXT NOT NULL,
  PRIMARY KEY (base, quote)
);
