# Golden set y suite de contrato del backend

Esta carpeta contiene el criterio de aceptación observable del CRUD de
productos, categorías y variantes. El QA define los casos y el implementador
solo cambia código de producción: un golden no se toca para que pase.

## Comandos

```bash
cargo test --test golden          # valida el schema y ejecuta todos los P/C/V
cargo test --test concurrency     # casos K de concurrencia
cargo test                        # suite completa
cat target/qa/golden-report.json  # resultado por caso (lo escribe el runner)
```

## Estructura

| Ruta | Contenido |
|---|---|
| `test/productos/P*.json` | Casos de `/products` |
| `test/categorias/C*.json` | Casos de `/categories` |
| `test/variantes/V*.json` | Casos de `/variants` |
| `test/schema/golden.schema.json` | JSON Schema de un caso |
| `test/schema/database.sql` | Esquema fixture que aplica el harness |
| `tests/common/harness.rs` | Base temporal, `app()`, peticiones en proceso |
| `tests/common/seeder.rs` | Resuelve `$ref` e inserta el `given` con SQL |
| `tests/common/factories/` | Datos de prueba válidos e inválidos en Rust |
| `tests/golden.rs` | Runner del golden set |
| `tests/concurrency.rs` | Casos K de concurrencia |

Cada caso corre con un archivo SQLite nuevo en un directorio temporal, creado y
borrado por el harness. No hay puertos, red ni estado compartido entre casos.

## Contrato de la aplicación

`backend::app()` debe resolver su base de datos desde `DATABASE_URL`
(`sqlite://<ruta-absoluta>`) al construir el router. El harness fija esa
variable justo antes de llamar a `app()` y serializa los casos con un mutex de
proceso. El esquema ya existe cuando la aplicación arranca: las migraciones
deben ser idempotentes (`IF NOT EXISTS`) o no ejecutarse en tests.

### Rutas

| Método | Ruta | Éxitos | Errores esperados |
|---|---|---|---|
| POST | `/products` | 201 | 400, 409, 413, 415, 422, 503 |
| GET | `/products` | 200 | 422 |
| GET | `/products/{id}` | 200 | 404 |
| GET | `/products/by-sku/{sku}` | 200 | 404 |
| PATCH | `/products/{id}` | 200 | 400, 404, 409, 422 |
| DELETE | `/products/{id}` | 204 | 404, 409 |
| POST | `/categories` | 201 | 422 |
| GET | `/categories` | 200 | 422 |
| GET | `/categories/{id}` | 200 | 404 |
| GET | `/categories/{id}/tree` | 200 | 404 |
| PATCH | `/categories/{id}` | 200 | 400, 404, 422 |
| DELETE | `/categories/{id}` | 204 | 404, 409 |
| POST | `/products/{id}/variants` | 201 | 404, 409, 422 |
| GET | `/products/{id}/variants` | 200 | 404 |
| GET | `/variants/{id}` | 200 | 404 |
| PATCH | `/variants/{id}` | 200 | 400, 404, 409, 422 |
| DELETE | `/variants/{id}` | 204 | 404, 409 |

### Formas de respuesta

Producto (POST 201, GET 200): `price` de cada variante es el CLP canónico,
`children` es recursivo y cada nivel se ordena por `id` ascendente.

```json
{
  "id": 1,
  "name": "Camiseta básica",
  "description_md": "",
  "sku": "NS-000001",
  "barcode": "4006381333931",
  "brand": "Nullstore",
  "status": "draft",
  "category_id": 1,
  "created_at": "2026-01-01T00:00:00Z",
  "updated_at": "2026-01-01T00:00:00Z",
  "images": [{ "id": 1, "url": "https://cdn.example.com/a.jpg", "alt": "", "position": 0, "is_primary": true }],
  "variants": [{ "id": 1, "parent_id": null, "sku": "NS-000001-R", "barcode": "4006381334013", "price": 19990, "attrs": {}, "children": [] }]
}
```

Variante standalone (POST `/products/{id}/variants`, GET `/variants/{id}`) añade
`product_id` y mantiene `children`.

Categoría y árbol:

```json
{ "id": 1, "parent_id": null, "name": "Raíz", "slug": "raiz" }
```

```json
{ "root_id": 1, "count": 2, "nodes": [{ "id": 1, "parent_id": null, "name": "Raíz", "slug": "raiz", "depth": 0 }] }
```

Listas de productos y categorías: `{ "items": [...], "total": N, "limit": N, "offset": N }`.

### Envelope de error

Todo error devuelve el mismo objeto; `errors` siempre es un array (vacío si el
error no es de campo):

```json
{
  "code": "validation_error",
  "errors": [
    { "field": "images[0].url", "code": "invalid_url", "message": "..." }
  ]
}
```

`field` usa ruta con puntos y corchetes para anidar
(`variants[1].children[0].sku`). `message` es libre y no se afirma.

| HTTP | `code` | Cuándo |
|---|---|---|
| 400 | `bad_request` | PATCH sin campos |
| 400 | `malformed_json` | JSON inválido |
| 404 | `not_found` | Recurso inexistente |
| 405 | `method_not_allowed` | Método no soportado |
| 409 | `conflict` | Unicidad o dependencia |
| 413 | `payload_too_large` | Cuerpo > 1 MiB |
| 415 | `unsupported_media_type` | Content-Type distinto de JSON |
| 422 | `validation_error` | Campo inválido |
| 503 | `exchange_rate_unavailable` | Tasa USD/CLP ausente o vencida |

Códigos de `errors[].code` usados por el golden:

`invalid_length`, `invalid_chars`, `invalid_format`, `invalid_enum`,
`invalid_value`, `not_found`, `invalid_url`, `invalid_barcode`,
`invalid_currency`, `invalid_price`, `invalid_attrs`, `invalid_limit`,
`invalid_offset`, `invalid_sort`, `unknown_field`, `immutable_field`,
`duplicate_sku`, `duplicate_ref`, `multiple_primary`,
`duplicate_position`, `has_children`, `has_variants`, `has_products`,
`invalid_parent`, `cycle`, `too_many`, `too_deep`, `slug_underivable`.

### Reglas de validación

- **name**: 1–255 caracteres (no bytes), sin caracteres de control.
- **sku**: `^[A-Z][A-Z0-9]*(-[A-Z0-9]+)*$`, 3–64 caracteres. Único en el
  espacio global producto + variante.
- **barcode**: GTIN-8/12/13/14, solo dígitos y checksum módulo 10 correcto. No
  es único: puede repetirse entre productos o variantes.
- **status**: `draft` | `active` | `archived`.
- **price**: canónico en CLP, entero entre 1 y 999 999 999. `currency` es
  `CLP` o `USD`; USD se convierte con `exchange_rate` (redondeo half-up) y
  la tasa vencida da 503 y rollback.
- **attrs**: objeto con hasta 64 claves `^[a-z][a-z0-9_]{0,31}$`, valores
  escalares y 16 KiB máximo serializados.
- **images**: `url` http/https; `position` única por producto; como máximo una
  `is_primary`.
- **variantes anidadas**: hasta 100 por producto y profundidad 20.
- **categories.slug**: generado desde `name` (minúsculas, sin acentos, guiones),
  inmutable y único; colisión añade `-2`, `-3`…
- **paginación**: `limit` 1–100 (por defecto 20), `offset` ≥ 0, `sort` en
  `id`, `name`, `sku`, `created_at`, `updated_at` (prefijo `-` = descendente).
- **payload**: máximo 1 MiB, `Content-Type: application/json`, sin campos
  desconocidos.

## Formato de un caso

```json
{
  "id": "P03a",
  "description": "Rechazar producto con nombre vacío",
  "given": { "categories": [{ "ref": "cat1", "name": "Raíz", "slug": "raiz" }] },
  "request": { "method": "POST", "path": "/products", "body": { "name": "" } },
  "then": [],
  "expect": {
    "status": 422,
    "body": { "code": "validation_error", "errors": [{ "field": "name", "code": "invalid_length" }] },
    "db": { "product": 0 }
  }
}
```

- Un archivo por caso e id único con prefijo de carpeta (P, C, V).
- `given` es opcional. Claves: `categories`, `products`, `images`,
  `variants`, `metrics`, `exchange_rates`, `sql`.
- `request` admite `body`, `body_raw` (texto crudo) o `pad`
  (`{field, bytes}` rellena un campo para probar cuerpos grandes) y
  `headers`.
- `then` permite pasos posteriores (por ejemplo GET tras DELETE).
- `expect.headers` compara cabeceras sin distinguir mayúsculas.

### `given` y referencias

Cada fixture puede declarar `ref`; cualquier FK (`category_id`,
`product_ref`, `parent_ref`…) acepta `{ "$ref": "nombre" }`. El seeder
inserta con SQL directo en este orden y asigna ids deterministas 1, 2, … por
tabla, salvo `id` explícito:

1. `categories` (padres antes que hijas; `parent_ref` se resuelve en pasadas)
2. `products` y sus `images`/`variants` anidadas
3. `images` y `variants` de nivel superior
4. `metrics`
5. `exchange_rates`
6. `sql` (escape para árboles masivos, p. ej. 1000 niveles)

Las filas sembradas usan `created_at`/`updated_at` = `2026-01-01T00:00:00Z`
si no se declaran.

### Matching de `expect`

- `body`: subconjunto recursivo; solo se comparan las claves declaradas. Los
  arrays se comparan completos, elemento a elemento (mismo largo).
- `body.errors`: subconjunto por `field` + `code`, sin importar orden,
  mensajes ni errores extra. `[]` exige que no haya errores.
- `db`: número exacto de filas por tabla tras la petición.
- `db_rows`: cada fila declarada debe casar con exactamente una fila real en
  las columnas indicadas.
- Placeholders: `"$id"` entero ≥ 1, `"$rfc3339"` timestamp RFC3339,
  `"$any"` no nulo, `{"$gt": X}` mayor que X (número o texto). También se
  acepta la forma objeto de una clave: `{"$id": ...}`, `{"$rfc3339": ...}`,
  `{"$any": ...}`.
- Nunca se afirman ids ni timestamps concretos.

## Añadir un caso

1. Elige la carpeta y el siguiente id libre (`P25`, `C16`…).
2. Copia el caso más cercano y cambia una sola cosa.
3. Añade el `given` mínimo que aísle el comportamiento.
4. Declara status, `code`, `errors[].field/code` y el estado de BD. Una
   aserción que solo mira el status es insuficiente.
5. Ejecuta `cargo test --test golden`; el caso debe fallar por una aserción,
   no por pánico, JSON inválido o seeder.
6. Si el caso revela que el contrato estaba mal definido, corrígelo y
   justifícalo en `docs/qa-red-report.md`; nunca lo debilites para que pase.

## Cobertura y casos K

El golden contiene 114 casos (48 P, 26 C, 40 V); los bordes con varios escenarios se
separaron en sufijos `a`, `b`, … para respetar «un caso por archivo».

Los escenarios que necesitan varias peticiones en vuelo viven en
`tests/concurrency.rs`: C16 se ejecuta como **K03** (dos PATCH que formarían ciclo).
K01, K02, K04 y K05 cubren unicidad de SKU bajo carrera y barcode repetido.

## Clasificación de la corrida

- **rojo_correcto**: falla una aserción de status, cuerpo o BD.
- **rojo_ruta_ausente**: la ruta responde 404 genérico; el caso sigue siendo
  rojo válido, pero se agrupa para el implementador.
- **verde**: el comportamiento ya existe; queda como regresión.
- **error_de_harness**: fallo del propio test (seeder, schema, compilación). No
  es un rojo aceptable: el runner falla aparte.