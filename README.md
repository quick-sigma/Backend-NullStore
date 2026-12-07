# Backend — Tienda

API REST del catálogo construida con [Axum](https://github.com/tokio-rs/axum), persistida en SQLite y documentada con OpenAPI mediante [utoipa](https://github.com/juhaku/utoipa) y Swagger UI.

## Stack

| Componente | Versión | Rol |
| --- | --- | --- |
| Rust (edition 2024) | 1.89+ | Lenguaje y toolchain de Cargo |
| [Axum](https://github.com/tokio-rs/axum) | 0.8 | Framework HTTP y router |
| [Tokio](https://tokio.rs) | 1 | Runtime asíncrono y servidor TCP |
| [Serde](https://serde.rs) | 1 | Serialización/deserialización JSON |
| [rusqlite](https://github.com/rusqlite/rusqlite) | 0.43 | Acceso a SQLite |
| [utoipa](https://github.com/juhaku/utoipa) | 6 | Especificación OpenAPI desde el código |
| [utoipa-swagger-ui](https://github.com/juhaku/utoipa) | 10 | Swagger UI servida por la API |
| [tracing](https://github.com/tokio-rs/tracing) | 0.1 | Logs estructurados |
| [tracing-subscriber](https://github.com/tokio-rs/tracing) | 0.3 | Configuración de logs vía `RUST_LOG` |

Dependencias de desarrollo: `http-body-util`, `regex` y `tower` (suite de contrato en `tests/`).

## Estructura

```text
src/
├── main.rs          # Arranque: logs, Swagger UI, listener y puerto
├── lib.rs           # app(), documento OpenAPI y reexport de módulos
├── clock.rs         # RFC 3339 y epoch sin dependencias
├── error.rs         # AppError y sobre JSON de error
├── json.rs          # Lectura del cuerpo: 413, 415 y 400
├── models.rs        # Formas de respuesta
├── payload.rs       # Campos desconocidos/inmutables y rutas anidadas
├── query.rs         # limit, offset, sort y filtros de id
├── state.rs         # Conexión SQLite, PRAGMAs y migración idempotente
├── validate.rs      # Nombre, SKU, barcode GTIN, precio, attrs, URL y slug
├── domain/
│   ├── category.rs  # Slug único, ciclos, árbol recursivo y CRUD
│   ├── product.rs   # Alta transaccional, ficha, listado, PATCH y DELETE
│   └── variant.rs   # Bosque de variantes, refs, límites, USD/CLP y SKU global
└── routes/
    ├── mod.rs       # Router de la API
    ├── health.rs    # GET /health
    ├── categories.rs
    ├── products.rs
    └── variants.rs
```

El binario y la librería están separados: `app()` construye el router sin efectos secundarios de red, lo que permite montarlo en Swagger UI y probarlo en proceso.

## Requisitos

- Rust 1.89 o superior.
- SQLite (rusqlite enlaza el motor del sistema; no hace falta servidor).

## Configuración

La base se resuelve desde `DATABASE_URL` al construir el router:

```bash
DATABASE_URL=sqlite:///ruta/absoluta/tienda.sqlite cargo run
```

Sin la variable se usa una base SQLite en memoria (útil para `/health` y pruebas). El esquema se aplica con `CREATE TABLE IF NOT EXISTS`, así que convive con una base ya migrada.

El servidor escucha por defecto en `http://0.0.0.0:3000`; el puerto se cambia con `PORT`:

```bash
PORT=8080 cargo run
```

Los logs se controlan con `RUST_LOG` (por defecto `backend=info`).

## Endpoints

| Método | Ruta | Descripción |
| --- | --- | --- |
| GET | `/health` | Estado del servicio |
| GET/POST | `/categories` | Listado paginado / creación |
| GET/PATCH/DELETE | `/categories/{id}` | Ficha, edición y borrado |
| GET | `/categories/{id}/tree` | Subárbol con profundidad por nodo |
| GET/POST | `/products` | Listado paginado / alta transaccional |
| GET/PATCH/DELETE | `/products/{id}` | Ficha, edición y borrado |
| GET | `/products/by-sku/{sku}` | Ficha por SKU |
| GET/POST | `/products/{id}/variants` | Árbol / alta de variante |
| GET/PATCH/DELETE | `/variants/{id}` | Variante standalone con subárbol |
| GET | `/swagger-ui` | Swagger UI |
| GET | `/api-docs/openapi.json` | Especificación OpenAPI |

### Errores

Todo error devuelve el mismo sobre; `errors` siempre es un array:

```json
{
  "code": "validation_error",
  "errors": [
    { "field": "images[0].url", "code": "invalid_url", "message": "..." }
  ]
}
```

Códigos HTTP: `400`, `404`, `405`, `409`, `413`, `415`, `422` y `503` (tasa USD/CLP ausente o vencida).

### Reglas de negocio

- `name`: 1–255 caracteres, sin controles.
- `sku`: `^[A-Z][A-Z0-9]*(-[A-Z0-9]+)*$`, 3–64 caracteres, único en el espacio global producto + variante.
- `barcode`: GTIN-8/12/13/14 con checksum módulo 10; no único.
- `price`: CLP canónico entero (1–999 999 999); USD se convierte con la tasa vigente y redondeo half-up.
- `attrs`: hasta 64 claves `^[a-z][a-z0-9_]{0,31}$` con valores escalares y 16 KiB.
- Variantes: hasta 100 por producto y profundidad 20, con `ref`/`parent_ref` y detección de ciclos.
- Categorías: slug derivado e inmutable, único con sufijos `-2`, `-3`…, sin ciclos.
- Payload: máximo 1 MiB, `Content-Type: application/json` y sin campos desconocidos.

El contrato detallado y los casos de aceptación viven en [test/README.md](test/README.md).

## Pruebas

```bash
cargo test
```

- `cargo test --test concurrency`: 5 casos de concurrencia (unicidad de SKU bajo carrera, ciclos y barcode repetido).
- `cargo test --test golden`: 114 casos de contrato. El estado actual y los límites conocidos del harness están en [docs/golden-harness-notes.md](docs/golden-harness-notes.md).

## Notas de implementación

- Pool de conexiones de lectura (una por núcleo disponible) y una única conexión de escritura: las lecturas corren en paralelo bajo WAL y las escrituras conservan la atomicidad del dominio (unicidad de SKU, ciclos) en una sección crítica.
- Las altas de producto (producto + métrica + imágenes + variantes) y los borrados corren en transacción; cualquier error de validación o tasa vencida revierte todo.
- `product_metric` se crea con el producto y se elimina con él.

## Seguridad y dependencias

Las actualizaciones de seguridad y su justificación se documentan en
[docs/actualizacion-seguridad-2026-12.md](docs/actualizacion-seguridad-2026-12.md).

Verificación local:

```bash
cargo audit
cargo test
```
