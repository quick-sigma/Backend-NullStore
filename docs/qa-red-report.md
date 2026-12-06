# Reporte QA en rojo — golden set del CRUD

**Fecha:** 2026-12-06
**Commit base:** `42cb5e2` (Backend inicial con Axum, Swagger y health)
**Alcance:** contrato observable de `/products`, `/categories` y `/variants`.
**Estado:** suite compilada y ejecutada. 114 casos golden + 5 casos de concurrencia, todos en rojo por aserción.

## Comando reproducible

```bash
cd backend
cargo test --test golden          # valida el schema y ejecuta los 114 casos
cargo test --test concurrency     # ejecuta los 5 casos K
cat target/qa/golden-report.json  # salida máquina-legible por caso
```

Resultado observado:

| Suite | Casos | Verde | Rojo | Error de harness |
|---|---:|---:|---:|---:|
| `golden` | 114 | 0 | 114 | 0 |
| `concurrency` | 5 | 0 | 5 | 0 |
| `lib` (health existente) | 1 | 1 | 0 | 0 |

Tiempo de la corrida golden: ~25 s (una SQLite temporal por caso).

## Causa raíz común

El backend actual es el esqueleto del commit `42cb5e2`:

- `src/lib.rs:7-9` solo registra `GET /health`. No existe ninguna ruta del CRUD, así que
  el 404 lo produce el router de Axum, no un handler.
- No hay capa de base de datos: `Cargo.toml` no tiene cliente SQLite y `app()` no lee
  `DATABASE_URL`. El harness fija `DATABASE_URL=sqlite://<base temporal>` al construir
  el router; esa es la costura acordada para inyectar la BD.
- No hay migraciones ni esquema aplicado por la aplicación. El harness crea el esquema
  fixture (`test/schema/database.sql`); las migraciones del implementador deben ser
  idempotentes o no ejecutarse al arrancar.

Consecuencia: 103 casos fallan por status (404 genérico en vez del
status esperado) y 11 casos que esperan 404 fallan igualmente porque el
cuerpo no trae el envelope `{ "code": "not_found", "errors": [] }`. Ninguna aserción es
débil: todos los casos declaran `code`, `errors[].field/code` y/o estado de BD.

## Clasificación global

| Clasificación | Casos | Significado |
|---|---:|---|
| rojo correcto (ruta ausente) | 103 | Falla una aserción de status/cuerpo/BD; el router responde 404 genérico |
| rojo correcto | 11 | Falla el cuerpo o la BD aunque el status coincida |
| verde | 0 | Ninguno: no hay comportamiento implementado que conservar todavía |
| error de harness | 0 | Ninguno: el seeder, el schema y el harness funcionan |

## Detalle por caso

### Productos (test/productos, 48 casos)

| Caso | Esperado | Obtenido | Fallos | Clasificación |
|---|---|---|---|---|
| P01 | status 201, body ⊇ {"category_id":1,"created_at":"$rfc3339","description_md":"","id":"$id","images":[],"name":"Camiseta básica","sku":"NS-000001","st… | status 404; body: <cuerpo vacío>; db.product: 0 | status, body, db.product, db.product_metric | rojo correcto (ruta ausente) |
| P02 | status 201, body ⊇ {"id":"$id","images":[{"alt":"Frente","id":"$id","is_primary":true,"position":0,"url":"https://cdn.nullstore.dev/p/polera-frente.j… | status 404; body: <cuerpo vacío>; db.product: 0 | status, body, db.product, db.product_image, db.product_metric, db.variant | rojo correcto (ruta ausente) |
| P03a | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"invalid_length","field":"name"}]}, db = {"product":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| P03b | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"invalid_length","field":"name"}]}, db = {"product":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| P03c | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"invalid_chars","field":"name"}]}, db = {"product":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| P04 | status 201, body ⊇ {"id":"$id","name":"ññññññññññññññññññññññññññññññññññññññññññññññññññññññññññññññññññññññññññññññññññññññññññññññññññññññññññññññ… | status 404; body: <cuerpo vacío>; db.product: 0 | status, body, db.product, db.product_metric | rojo correcto (ruta ausente) |
| P05a | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"invalid_format","field":"sku"}]}, db = {"product":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| P05b | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"invalid_format","field":"sku"}]}, db = {"product":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| P05c | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"invalid_format","field":"sku"}]}, db = {"product":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| P05d | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"invalid_length","field":"sku"}]}, db = {"product":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| P05e | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"invalid_length","field":"sku"}]}, db = {"product":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| P06 | status 409, body ⊇ {"code":"conflict","errors":[{"code":"duplicate_sku","field":"sku"}]}, db = {"product":1,"product_metric":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| P07 | status 409, body ⊇ {"code":"conflict","errors":[{"code":"duplicate_sku","field":"sku"}]}, db = {"product":1,"variant":1} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| P08 | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"invalid_barcode","field":"barcode"}]}, db = {"product":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| P09 | status 201, body ⊇ {"barcode":"4006381333931","id":"$id"}, db = {"product":1} | status 404; body: <cuerpo vacío>; db.product: 0 | status, body, db.product | rojo correcto (ruta ausente) |
| P10a | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"invalid_enum","field":"status"}]}, db = {"product":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| P10b | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"invalid_enum","field":"status"}]}, db = {"product":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| P11 | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"not_found","field":"category_id"}]}, db = {"product":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| P12 | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"immutable_field","field":"created_at"}]}, db = {"product":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| P13 | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"invalid_url","field":"images[0].url"}]}, db = {"product":0,"product_image":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| P14a | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"multiple_primary","field":"images"}]}, db = {"product":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| P14b | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"duplicate_position","field":"images"}]}, db = {"product":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| P15 | status 201, body ⊇ {"id":"$id","variants":[{"attrs":{},"children":[],"price":95000,"sku":"NS-000015-USD"}]}, db = {"product":1,"product_metric":1,"va… | status 404; body: <cuerpo vacío>; db.product: 0 | status, body, db.product, db.product_metric, db.variant, db_rows.variant | rojo correcto (ruta ausente) |
| P16 | status 503, body ⊇ {"code":"exchange_rate_unavailable","errors":[]}, db = {"product":0,"product_metric":0,"variant":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| P17 | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"invalid_barcode","field":"variants[1].barcode"}]}, db = {"product":0,"product_metric… | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| P18a | status 200, body ⊇ {"category_id":1,"description_md":"","id":1,"images":[],"name":"Producto base","sku":"NS-200001","status":"draft","variants":[]}, … | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| P18b | status 200, body ⊇ {"category_id":1,"id":1,"sku":"NS-200001"}, db = {"product":1} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| P18c | status 404, body ⊇ {"code":"not_found","errors":[]} | status 404; body: <cuerpo vacío> | body | rojo correcto |
| P18d | status 404, body ⊇ {"code":"not_found","errors":[]} | status 404; body: <cuerpo vacío> | body | rojo correcto |
| P19a | status 400, body ⊇ {"code":"bad_request","errors":[]}, db = {"product":1} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| P19b | status 409, body ⊇ {"code":"conflict","errors":[{"code":"duplicate_sku","field":"sku"}]}, db = {"product":2} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| P19c | status 200, body ⊇ {"id":1,"name":"Actualizado","sku":"NS-200001","updated_at":"$rfc3339"}, db_rows = {"product":[{"id":1,"name":"Actualizado","updat… | status 404; body: <cuerpo vacío>; db_rows.product: 0 filas coinciden; tabla = [{"barcode":"4006381333931","brand":"Nullstore","category_id":1,"create… | status, body, db_rows.product | rojo correcto (ruta ausente) |
| P19d | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"immutable_field","field":"created_at"}]}, db_rows = {"product":[{"created_at":"2026-… | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| P19e | status 404, body ⊇ {"code":"not_found","errors":[]} | status 404; body: <cuerpo vacío> | body | rojo correcto |
| P20a | status 409, body ⊇ {"code":"conflict","errors":[{"code":"has_variants","field":"id"}]}, db = {"product":1,"variant":1} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| P20b | status 204, db = {"product":0,"product_metric":0,"variant":0} | status 404; db.product: 1; db.product_metric: 1 | status, db.product, db.product_metric, then[0].body | rojo correcto (ruta ausente) |
| P20c | status 404, body ⊇ {"code":"not_found","errors":[]} | status 404; body: <cuerpo vacío> | body | rojo correcto |
| P21a | status 415, body ⊇ {"code":"unsupported_media_type","errors":[]}, db = {"product":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| P21b | status 400, body ⊇ {"code":"malformed_json","errors":[]}, db = {"product":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| P21c | status 413, body ⊇ {"code":"payload_too_large","errors":[]}, db = {"product":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| P21d | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"unknown_field","field":"desconocido"}]}, db = {"product":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| P22a | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"invalid_limit","field":"limit"}]} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| P22b | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"invalid_limit","field":"limit"}]} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| P22c | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"invalid_offset","field":"offset"}]} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| P22d | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"invalid_sort","field":"sort"}]} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| P22e | status 200, body ⊇ {"items":[{"id":2,"name":"Beta"},{"id":1,"name":"Alfa"}],"total":2} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| P23 | status 200, body ⊇ {"items":[{"id":1,"name":"Alfa","sku":"NS-300001"},{"id":2,"name":"Beta","sku":"NS-300002"}],"limit":2,"offset":0,"total":3} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| P24 | status 200, body ⊇ {"items":[],"total":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |

### Categorías (test/categorias, 26 casos)

| Caso | Esperado | Obtenido | Fallos | Clasificación |
|---|---|---|---|---|
| C01 | status 201, body ⊇ {"id":"$id","name":"Raíz","parent_id":null,"slug":"raiz"}, db = {"category":1}, db_rows = {"category":[{"id":1,"name":"Raíz","pare… | status 404; body: <cuerpo vacío>; db.category: 0 | status, body, db.category, db_rows.category | rojo correcto (ruta ausente) |
| C02 | status 201, body ⊇ {"id":"$id","name":"Hija","parent_id":1,"slug":"hija"}, db = {"category":2} | status 404; body: <cuerpo vacío>; db.category: 1 | status, body, db.category | rojo correcto (ruta ausente) |
| C03a | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"invalid_length","field":"name"}]}, db = {"category":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| C03b | status 201, body ⊇ {"id":"$id","name":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa… | status 404; body: <cuerpo vacío>; db.category: 0 | status, body, db.category | rojo correcto (ruta ausente) |
| C03c | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"invalid_length","field":"name"}]}, db = {"category":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| C03d | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"invalid_chars","field":"name"}]}, db = {"category":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| C04 | status 201, body ⊇ {"slug":"cafe-munu"}, db_rows = {"category":[{"slug":"cafe-munu"}]} | status 404; body: <cuerpo vacío>; db_rows.category: 0 filas coinciden; tabla = [] | status, body, db_rows.category | rojo correcto (ruta ausente) |
| C05a | status 201, body ⊇ {"slug":"cafe-2"}, db = {"category":2}, db_rows = {"category":[{"id":2,"slug":"cafe-2"}]} | status 404; body: <cuerpo vacío>; db.category: 1 | status, body, db.category, db_rows.category | rojo correcto (ruta ausente) |
| C05b | status 201, body ⊇ {"slug":"cafe-3"}, db = {"category":3} | status 404; body: <cuerpo vacío>; db.category: 2 | status, body, db.category | rojo correcto (ruta ausente) |
| C06 | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"slug_underivable","field":"name"}]}, db = {"category":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| C07 | status 200, body ⊇ {"id":1,"name":"Otro nombre","slug":"raiz"}, db_rows = {"category":[{"id":1,"name":"Otro nombre","slug":"raiz"}]} | status 404; body: <cuerpo vacío>; db_rows.category: 0 filas coinciden; tabla = [{"id":1,"name":"Raíz","parent_id":null,"slug":"raiz"}] | status, body, db_rows.category | rojo correcto (ruta ausente) |
| C08a | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"not_found","field":"parent_id"}]}, db = {"category":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| C08b | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"invalid_value","field":"parent_id"}]}, db = {"category":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| C08c | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"invalid_value","field":"parent_id"}]}, db = {"category":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| C09 | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"cycle","field":"parent_id"}]}, db_rows = {"category":[{"id":1,"parent_id":null}]} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| C10 | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"cycle","field":"parent_id"}]} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| C11 | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"cycle","field":"parent_id"}]} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| C12 | status 200, body ⊇ {"id":2,"parent_id":null,"slug":"b"}, db_rows = {"category":[{"id":2,"parent_id":null}]} | status 404; body: <cuerpo vacío>; db_rows.category: 0 filas coinciden; tabla = [{"id":1,"name":"A","parent_id":null,"slug":"a"},{"id":2,"name":"B","p… | status, body, db_rows.category | rojo correcto (ruta ausente) |
| C13a | status 409, body ⊇ {"code":"conflict","errors":[{"code":"has_children","field":"id"}]}, db = {"category":2} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| C13b | status 409, body ⊇ {"code":"conflict","errors":[{"code":"has_products","field":"id"}]}, db = {"category":1,"product":1} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| C14a | status 200, body ⊇ {"count":1000,"root_id":1}, db = {"category":1000} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| C14b | status 200, body ⊇ {"count":1,"nodes":[{"depth":0,"id":1000,"name":"N999","parent_id":999,"slug":"n999"}],"root_id":1000} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| C15a | status 404, body ⊇ {"code":"not_found","errors":[]} | status 404; body: <cuerpo vacío> | body | rojo correcto |
| C15b | status 200, body ⊇ {"items":[{"id":2,"name":"B","parent_id":1},{"id":3,"name":"C","parent_id":1}],"limit":2,"offset":0,"total":3} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| C15c | status 200, body ⊇ {"id":1,"name":"Raíz","parent_id":null,"slug":"raiz"} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| C15d | status 404, body ⊇ {"code":"not_found","errors":[]} | status 404; body: <cuerpo vacío> | body | rojo correcto |

### Variantes (test/variantes, 40 casos)

| Caso | Esperado | Obtenido | Fallos | Clasificación |
|---|---|---|---|---|
| V01 | status 201, body ⊇ {"attrs":{"color":"rojo"},"children":[{"attrs":{"talla":"M"},"children":[],"price":21990,"sku":"NS-100002"}],"id":"$id","parent_id… | status 404; body: <cuerpo vacío>; db.variant: 0 | status, body, db.variant | rojo correcto (ruta ausente) |
| V02a | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"invalid_parent","field":"parent_id"}]}, db = {"variant":1} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| V02b | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"not_found","field":"parent_id"}]}, db = {"variant":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| V03a | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"cycle","field":"parent_id"}]}, db_rows = {"variant":[{"id":1,"parent_id":null}]} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| V03b | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"cycle","field":"parent_id"}]} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| V04a | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"invalid_price","field":"price"}]}, db = {"variant":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| V04b | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"invalid_price","field":"price"}]}, db = {"variant":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| V04c | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"invalid_price","field":"price"}]}, db = {"variant":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| V04d | status 201, body ⊇ {"id":"$id","price":999999999}, db = {"variant":1}, db_rows = {"variant":[{"price_clp":999999999}]} | status 404; body: <cuerpo vacío>; db.variant: 0 | status, body, db.variant, db_rows.variant | rojo correcto (ruta ausente) |
| V04e | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"invalid_price","field":"price"}]}, db = {"variant":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| V04f | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"invalid_price","field":"price"}]}, db = {"variant":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| V05 | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"invalid_currency","field":"currency"}]}, db = {"variant":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| V06 | status 201, body ⊇ {"id":"$id","price":11723}, db = {"variant":1}, db_rows = {"variant":[{"price_clp":11723,"sku":"NS-105002"}]} | status 404; body: <cuerpo vacío>; db.variant: 0 | status, body, db.variant, db_rows.variant | rojo correcto (ruta ausente) |
| V07a | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"invalid_attrs","field":"attrs"}]}, db = {"variant":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| V07b | status 201, body ⊇ {"attrs":{},"id":"$id"}, db = {"variant":1} | status 404; body: <cuerpo vacío>; db.variant: 0 | status, body, db.variant | rojo correcto (ruta ausente) |
| V07c | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"invalid_attrs","field":"attrs"}]}, db = {"variant":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| V07d | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"invalid_attrs","field":"attrs"}]}, db = {"variant":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| V07e | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"invalid_attrs","field":"attrs"}]}, db = {"variant":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| V07f | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"invalid_attrs","field":"attrs"}]}, db = {"variant":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| V08a | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"invalid_format","field":"sku"}]}, db = {"variant":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| V08b | status 409, body ⊇ {"code":"conflict","errors":[{"code":"duplicate_sku","field":"sku"}]}, db = {"variant":1} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| V09a | status 201, body ⊇ {"barcode":"4006381334501","id":"$id"}, db = {"variant":2} | status 404; body: <cuerpo vacío>; db.variant: 1 | status, body, db.variant | rojo correcto (ruta ausente) |
| V09b | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"invalid_barcode","field":"barcode"}]}, db = {"variant":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| V10a | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"duplicate_ref","field":"variants[1].ref"}]}, db = {"product":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| V10b | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"not_found","field":"variants[0].parent_ref"}]}, db = {"product":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| V10c | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"cycle","field":"variants"}]}, db = {"product":0,"variant":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| V10d | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"cycle","field":"variants[0].parent_ref"}]}, db = {"product":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| V11a | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"too_many","field":"variants"}]}, db = {"product":0,"variant":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| V11b | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"too_deep","field":"variants"}]}, db = {"product":0,"variant":0} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| V12 | status 422, body ⊇ {"code":"validation_error","errors":[{"code":"invalid_barcode","field":"variants[1].barcode"}]}, db = {"product":0,"product_metric… | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| V13a | status 409, body ⊇ {"code":"conflict","errors":[{"code":"has_children","field":"id"}]}, db = {"variant":2} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| V13b | status 204, db = {"product":1,"variant":1} | status 404; db.variant: 2 | status, db.variant | rojo correcto (ruta ausente) |
| V14 | status 200, body ⊇ {"count":4,"product_id":1,"variants":[{"children":[{"children":[{"children":[],"id":3,"sku":"NS-120003"}],"id":2,"sku":"NS-120002"… | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| V15a | status 200, body ⊇ {"children":[],"id":1,"parent_id":null,"product_id":1,"sku":"NS-900020"} | status 404; body: <cuerpo vacío> | status, body | rojo correcto (ruta ausente) |
| V15b | status 404, body ⊇ {"code":"not_found","errors":[]} | status 404; body: <cuerpo vacío> | body | rojo correcto |
| V16 | status 404, body ⊇ {"code":"not_found","errors":[]} | status 404; body: <cuerpo vacío> | body | rojo correcto |
| V17a | status 404, body ⊇ {"code":"not_found","errors":[]} | status 404; body: <cuerpo vacío> | body | rojo correcto |
| V17b | status 404, body ⊇ {"code":"not_found","errors":[]} | status 404; body: <cuerpo vacío> | body | rojo correcto |
| V17c | status 200, body ⊇ {"id":1,"price":2500,"sku":"NS-900030"}, db_rows = {"variant":[{"id":1,"price_clp":2500}]} | status 404; body: <cuerpo vacío>; db_rows.variant: 0 filas coinciden; tabla = [{"attrs":"{}","barcode":"4006381334952","id":1,"parent_id":null,"price… | status, body, db_rows.variant | rojo correcto (ruta ausente) |
| V17d | status 404, body ⊇ {"code":"not_found","errors":[]} | status 404; body: <cuerpo vacío> | body | rojo correcto |


## Casos de concurrencia (Rust, fuera del JSON)

C16 se ejecuta como K03; el resto cubre invariantes que un caso JSON de una sola
petición no puede expresar.

| Caso | Escenario | Esperado | Obtenido | Clasificación |
|---|---|---|---|---|
| K01 | Dos `POST /products` simultáneos con el mismo SKU | `[201, 409]`, 1 fila | `[404, 404]`, 0 filas | rojo correcto |
| K02 | Ocho `POST /products` simultáneos con el mismo SKU | 1×201, resto 409, 1 fila | 8×404, 0 filas | rojo correcto |
| K03 | Dos `PATCH /categories` que formarían ciclo (C16) | `[200, 422]`, sin ciclo | `[404, 404]` | rojo correcto |
| K04 | Dos `POST /products/1/variants` con el mismo SKU | `[201, 409]`, 1 fila | `[404, 404]`, 0 filas | rojo correcto |
| K05 | Dos `POST /products` con el mismo barcode y distinto SKU | 2×201 | 2×404 | rojo correcto |

Los cinco fallan en `assert_eq!` de status/conteo, no por pánico del harness. K03 además
verifica ausencia de ciclos recorriendo `category.parent_id`.

## Correcciones de QA durante la construcción

Ninguna cambió un caso para hacerlo pasar; se corrigieron defectos del propio golden o
del andamiaje y se justifican aquí:

1. **P06** esperaba `product_metric: 1` tras un 409. Los productos sembrados no crean
   métrica y un alta rechazada no debe crear nada. Se corrigió a `0`.
2. **V07a–V07f** usaban SKUs con sufijo minúscula (`NS-1070b`), lo que habría hecho que
   el caso fallara por `sku` en vez de por `attrs`. Se cambiaron a sufijos numéricos.
3. **`golden.schema.json`**: el `oneOf` de `request` aceptaba a la vez `body` y
   `body_raw`. Se reemplazó por alternativas mutuamente excluyentes; los 114
   casos validan ahora contra el schema.
4. **Harness**: préstamos temporales en `tokio::join!` y conversión de filas SQLite a
   JSON. Son defectos del andamiaje, no del contrato.
5. **`src/main.rs`**: `cargo fmt` reajustó una línea preexistente (sin cambio de lógica).
   Se conserva para que `cargo fmt --check` pase; es el único toque a `src/`.

## Discrepancias con el material de diseño (a resolver por el implementador)

Estas no bloquean la suite, pero el contrato del golden manda sobre el material previo:

1. **`Tienda/compose.yaml` levanta rqlite por HTTP** (el compose de la base de datos
   se movió de `Database/` a la raíz de Tienda), no un archivo SQLite. El harness no lo
   usa: crea un archivo SQLite temporal por caso. La aplicación debe soportar
   `DATABASE_URL` con forma `sqlite://<ruta>`.
2. **`Database/schema/sqlite.sql` no coincide con el contrato congelado**:
   - `product_image.s3_key` frente a `url` (decisión cerrada: imágenes por URL).
   - falta `category.slug` único y su generación.
   - `variant.price` es `REAL` sin moneda; el contrato usa `price_clp INTEGER` canónico.
   - falta `exchange_rate` para la conversión USD/CLP y su vencimiento.
   El esquema mínimo que asumen los casos está en `test/schema/database.sql`; las
   migraciones reales deben contener esas tablas/columnas.
3. **Rutas**: el diseño hablaba de `GET /products/{sku}`; el golden fija
   `GET /products/{id}` y `GET /products/by-sku/{sku}`.
4. **Envelope y formas de respuesta** no estaban definidos. Quedan congelados en
   `test/README.md` (sección «Contrato de la aplicación»), incluida la lista de
   `code`/`errors[].code`, el shape de listas `{items,total,limit,offset}` y del árbol
   `{root_id,count,nodes[]}`.

## Criterios de aceptación

- [x] `cargo test --test golden` compila y ejecuta los 114 casos.
- [x] Todos los JSON validan contra `test/schema/golden.schema.json`
      (`golden_cases_validan_contra_el_schema`).
- [x] Cada ruta del CRUD tiene camino feliz, 404, error de campo, conflicto y
      parámetro inválido (ver cobertura P/C/V).
- [x] Cada caso usa una base temporal nueva y se borra al terminar; sin red, puertos
      ni estado compartido (salvo el mutex que serializa `DATABASE_URL`).
- [x] No se modificó lógica de producción: solo `Cargo.toml` (dev-deps), `tests/`,
      `test/`, `docs/` y el reajuste de formato de `src/main.rs`.
- [x] Reporte reproducible con un comando y detalle por caso.
- [x] `cargo fmt --check` y `cargo clippy --all-targets --all-features -D warnings`
      pasan en la suite.

## Orden sugerido para poner verde

1. Infraestructura: `app()` con estado desde `DATABASE_URL`, pool SQLite y envelope de
   error común; migraciones idempotentes compatibles con `test/schema/database.sql`.
2. Categorías (C01–C15): CRUD, slug, ciclos, árbol y paginación.
3. Productos (P01–P24): validación, transacción de alta con imágenes/variantes,
   métrica, SKU global y conversión USD/CLP.
4. Variantes (V01–V17): árbol, límites, `attrs`, unicidad y borrado.
5. Concurrencia (K01–K05): unicidad bajo carrera y validación de ciclos con
   transacción/escritura serializada.
6. Reejecutar `cargo test --test golden && cargo test --test concurrency`; cada rojo
   que quede debe ser un defecto real, no un cambio de test.

## Cómo leer el detalle

`target/qa/golden-report.json` contiene, por caso: `expected`, `status_expected`,
`status_observed`, la lista de `failures` con `expectation/expected/actual`, el
snapshot de conteos por tabla y la `classification`. El reporte se regenera en cada
`cargo test --test golden`.

## Cobertura por carpeta

| Carpeta | Casos |
|---|---:|
| `test/productos` | 48 |
| `test/categorias` | 26 |
| `test/variantes` | 40 |
| `tests/concurrency.rs` | 5 |
