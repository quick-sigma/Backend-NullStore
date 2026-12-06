# Reporte de calidad para el developer

**Fecha:** 2026-12-06
**Proyecto:** `backend` (Axum + SQLite + utoipa)
**Alcance:** árbol de trabajo actual (7 archivos modificados + 147 nuevos sin seguimiento).
**Regla de oro:** para poner verde la suite, corrige la causa. No debilites aserciones, no añadas `#[allow(...)]` sin justificación y no cambies configuración de lints/formato para evadir un fallo.

## Comandos reproducibles

```bash
cargo fmt -- --check
cargo clippy --all-targets -- -D warnings
cargo test --no-fail-fast
cargo test --test golden            # detalle por caso -> target/qa/golden-report.json
cargo audit
```

---

## 1. Resumen ejecutivo

El backend ya implementa el contrato: **100/114** casos golden verdes, **5/5** de concurrencia y **9/9** tests unitarios. Quedan **2 bloqueos**:

1. **`cargo test` en rojo**: 14 casos del golden fallan por inconsistencias del propio golden/harness, no por comportamiento de la API (detalle en §3).
2. **`cargo audit` con 1 advisory**: `libsqlite3-sys 0.30.1` vía `rusqlite 0.32.1` (§4).

Además hay deuda de complejidad y mantenibilidad en el dominio de variantes/productos (§6) y algunos panics de arranque en producción (§5).

## 2. Estado de los chequeos

| Chequeo | Estado | Evidencia |
|---|---|---|
| `cargo fmt -- --check` | ✅ | Sin diferencias |
| `cargo clippy --all-targets -- -D warnings` | ✅ | Sin warnings |
| `ast-grep` (unwrap/expect/panic) | ✅/⚠️ | Sin `unwrap()` fuera de tests; `expect`/`panic!` de producción solo en `src/state.rs` |
| `static-analysis` (MCP) | ⚠️ | Sin issues por archivo; hotspots de complejidad en §7 |
| `synrag` | ⚠️ | Colección vacía (0 documentos) en este entorno: no hubo análisis de radio de impacto |
| `cargo test` | ❌ | `lib` 9/9 ✅ · `concurrency` 5/5 ✅ · `golden` 1 ✅ (schema) y 1 ❌ (14/114 rojos) |
| `cargo audit` | ❌ | 1 vulnerability: `RUSTSEC-2026-0459` |

---

## 3. P0 — Bloqueantes de la suite golden

### P0.1 Placeholders escritos como cadena (13 casos)

**Síntoma** (`target/qa/golden-report.json`):

```text
P01  esperado 201 obtenido 201
     [{"expectation":"id","expected":"\"$id\"","actual":"1"},
      {"expectation":"created_at","expected":"\"$rfc3339\"","actual":"\"2026-12-06T19:22:21Z\""}]
```

**Casos afectados:** `P01`, `P02`, `P04`, `P09`, `P15`, `P19c`, `C01`, `C03b`, `V01`, `V04d`, `V06`, `V07b`, `V09a`.

**Causa raíz:** `tests/common/assert.rs:236-262` (`placeholder_matches`) solo reconoce placeholders cuando el valor esperado es un **objeto** de una clave (`{"$id": ...}`). Los casos usan **cadenas**: `"id": "$id"`, `"updated_at": "$rfc3339"` (p. ej. `test/productos/P01-crear-minimo-valido.json:28`). `test/README.md:215-217` documenta la forma objeto.

**Opciones de arreglo:**

- **A (recomendada):** extender `placeholder_matches` para aceptar también `Value::String`:
  - `"$id"` → entero ≥ 1
  - `"$rfc3339"` → regex RFC 3339 ya definida en `assert.rs:39-42`
  - `"$any"` → no nulo
  Mantener la forma objeto por compatibilidad y actualizar `test/README.md`.
- **B:** cambiar los 13 JSON a la forma objeto. Implica tocar 13 archivos de contrato y pierde legibilidad.

**Aceptación:** `cargo test --test golden` verde, sin cambiar ninguna expectativa de comportamiento (status, `code`, `errors`, `db`, `db_rows`).

### P0.2 `$ref` dentro del cuerpo de la petición (C02)

**Síntoma:** `C02` espera `201` y obtiene `422`; la BD queda con 1 categoría en vez de 2.

**Causa raíz:** `test/categorias/C02-crear-hija.json:18-20` envía `"parent_id": {"$ref": "cat1"}`. El `$ref` se resuelve solo en `given` (`tests/common/seeder.rs:344-371`); `tests/common/harness.rs:297-310` serializa el cuerpo de la petición tal cual. La API recibe un objeto donde espera un id y responde `422` correctamente.

**Opciones de arreglo:**

- **A:** resolver `$ref` del `request` en el harness reutilizando los refs del seeder (si `$ref` en peticiones es una convención soportada).
- **B (mínima):** cambiar `C02` a `"parent_id": 1` y documentar que `$ref` solo aplica a `given`.

**Aceptación:** `C02` verde con `parent_id: 1` en la respuesta y `category: 2` en BD.

> Ambos P0 ya están descritos en `docs/golden-harness-notes.md:14-46`. La suite seguirá roja hasta que uno de los dos lados se corrija, porque `tests/golden.rs:179-184` exige `red == 0`.
>
> Nota: `docs/qa-red-report.md` describe el estado del commit base (114/114 rojos). Está desactualizado frente al estado actual; conviene archivarlo o marcarlo como histórico para no confundir al equipo.

---

## 4. P1 — Seguridad

### `RUSTSEC-2026-0459` en `libsqlite3-sys 0.30.1`

| Campo | Valor |
|---|---|
| Crate afectado | `libsqlite3-sys 0.30.1` (transitiva de `rusqlite 0.32.1`) |
| Advisory | `RUSTSEC-2026-0459` — CVE-2026-119375 |
| Severidad | 6.8 (media) |
| Corrección | `libsqlite3-sys >= 0.39.0` |

**Acción:**

1. Subir `rusqlite` en `Cargo.toml` a una versión corregida (la última publicada es **0.43.0**), por ejemplo:
   ```bash
   cargo update -p rusqlite
   ```
2. Revisar cambios de API de `rusqlite` (0.32 → 0.43) y ajustar el código si hace falta.
3. Reejecutar `cargo test`, `cargo clippy --all-targets -- -D warnings` y `cargo audit`.

**Matiz:** el proyecto no activa la feature `bundled`, así que enlaza el SQLite del sistema. Aun así hay que subir el crate y verificar también la versión/parchado del SQLite del sistema operativo.

---

## 5. P2 — Robustez y arquitectura

### 5.1 Panics de arranque en producción

`src/state.rs:31-42` y `50-62` usan `expect`/`panic!` para abrir la BD, PRAGMAs, migración y `DATABASE_URL` no soportada.

**Sugerencia:** hacer que `connect()` devuelva `Result<Connection, AppError>` (o un error propio), registrar el fallo con `tracing::error!` y dejar que `main` termine con mensaje legible en vez de pánico. `app()` podría devolver `Result<Router>`.

### 5.2 I/O síncrona dentro del runtime async

Los handlers toman el `tokio::sync::Mutex` y ejecutan llamadas síncronas de `rusqlite` en el worker de Tokio (p. ej. `src/routes/products.rs:43-47`, `src/routes/categories.rs:41-45`). Esto serializa todas las peticiones y puede bloquear el executor bajo carga.

**Sugerencia:** mover el acceso a BD a `tokio::task::spawn_blocking` con un pool de conexiones (o un hilo dedicado). Si todo el acceso pasa a `spawn_blocking`, un `std::sync::Mutex` es suficiente y más barato que el de Tokio.

### 5.3 N+1 en el listado de productos

`src/domain/product.rs:214-219`: por cada id del listado se llama a `load_product`, que a su vez consulta producto, imágenes y variantes. Con `limit=100` son cientos de consultas por petición.

**Sugerencia:** cargar imágenes y variantes en lote (`WHERE product_id IN (...)`) o una consulta con `JOIN` y agrupar en memoria.

### 5.4 Parseo RFC 3339 demasiado permisivo

`src/clock.rs:34-88` valida mes 1–12 y día 1–31, pero no hora/minuto/segundo, días por mes ni el rango del offset. `2026-02-31T99:99:99Z` se acepta. Se usa para vigencia de la tasa USD/CLP (`src/domain/variant.rs:452`) y timestamps.

**Sugerencia:** validar rangos y días reales por mes, y añadir tests unitarios para los casos inválidos.

---

## 6. P3 — Mantenibilidad

| Hallazgo | Ubicación | Sugerencia |
|---|---|---|
| `update` de variante de ~207 líneas con bloques de validación repetidos | `src/domain/variant.rs:756-963` | Extraer parsers por campo y un helper común para construir el `UPDATE` dinámico |
| `resolve` con anidamiento 9 (MI 55.6) | `src/domain/variant.rs:334-395` | Dividir el match en funciones pequeñas (`resolve_parent_ref`, `detect_cycles`) |
| `load_rows` (ciclo 10, MI 52) y `load_product` (ciclo 12, MI 52.8, crítico) | `src/domain/variant.rs:605-623`, `src/domain/product.rs:389-448` | Separar mapeo de filas en helpers y reducir ramas |
| `list` de productos y categorías (MI ~54) | `src/domain/product.rs:185-226`, `src/domain/category.rs:118-158` | Compartir paginación/orden y eliminar N+1 |
| Seeder complejo (ciclo 167 / cognitiva 190) | `tests/common/seeder.rs` | Dividir `insert_image` y `insert_variant_tree` |
| Dependencias duplicadas | `Cargo.toml:8` vs `20` (`rusqlite`), `10` vs `21` (`serde_json`) | Quitar de `[dev-dependencies]` lo que ya está en `[dependencies]` |
| Esquema duplicado | `src/state.rs:66-129` vs `test/schema/database.sql` | Una sola fuente (`include_str!` o carpeta de migraciones) |
| `attrs` corrupto en BD se convierte en `{}` en silencio | `src/domain/variant.rs:619` | Registrar warning o devolver error de datos |
| OpenAPI declara `serde_json::Value` en vez del tipo real | `src/routes/products.rs:28`, `src/routes/categories.rs:28`, `src/routes/variants.rs:27` | Usar `ProductView`, `CategoryView`, `VariantView` en `body = ...` |
| `tracing::error!(message, ...)` registra `message` como campo | `src/error.rs:110-113` | `tracing::error!("{message}")` o `error!(%message, ...)` |
| Validador JSON Schema propio (~250 líneas) | `tests/common/golden.rs` | Valorar el crate `jsonschema` si no hay una razón deliberada para no depender de él |

---

## 7. Métricas de complejidad (`static-analysis` MCP)

| Archivo | LOC | Funciones | Ciclo total | Cognitiva | Anid. máx. | MI medio |
|---|---:|---:|---:|---:|---:|---:|
| `src/domain/variant.rs` | 1042 | 30 | 194 | 169 | 10 | 81 |
| `src/domain/product.rs` | 656 | 18 | 153 | 117 | 8 | 84 |
| `src/domain/category.rs` | 406 | 11 | 96 | 82 | 6 | 85 |
| `src/validate.rs` | 319 | 18 | 54 | 29 | — | — |
| `src/clock.rs` | 155 | 10 | 39 | 20 | — | — |
| `tests/common/seeder.rs` | 427 | 15 | 167 | 190 | 7 | 85 |

Funciones de mayor riesgo: `product::load_product` (crítico), `product::list`, `category::list`, `variant::load_rows`, `variant::resolve`, `variant::sku_conflicts`, `seeder::insert_image`.

---

## 8. Checklist de cierre

- [ ] `cargo fmt -- --check` limpio
- [ ] `cargo clippy --all-targets -- -D warnings` limpio
- [ ] `cargo test --no-fail-fast` completamente verde (golden incluido)
- [ ] `cargo audit` sin vulnerabilidades
- [ ] Sin nuevos `#[allow(...)]` sin justificación
- [ ] Sin aserciones del golden debilitadas ni casos cambiados solo para pasar
- [ ] `docs/qa-red-report.md` actualizado o marcado como histórico

---

## Estado posterior (2026-12-06)

- [x] **P0.1** placeholders en cadena: `assert.rs` acepta cadena y objeto; `test/README.md` actualizado.
- [x] **P0.2** `$ref` en `C02`: el caso usa `parent_id: 1`.
- [x] **P1** `RUSTSEC-2026-0459`: `rusqlite 0.43` (`libsqlite3-sys 0.40`); `cargo audit` limpio.
- [x] **P2.1** panics de arranque: `try_app()`/`try_connect()`; `app()`/`connect()` quedan como envoltorios documentados.
- [x] **P2.2** I/O síncrona: pool de lectores + escritor único + `spawn_blocking` acotado por semáforo, con WAL.
- [x] **P2.3** N+1: carga en lote de productos, imágenes y variantes.
- [x] **P2.4** RFC 3339: rangos de hora/minuto/segundo, días por mes y bisiestos, con tests unitarios.
- [x] **P3** `tracing::error!` corregido; `attrs` corrupto registra warning; respuestas OpenAPI tipadas con `ToSchema` y `no_recursion`; dependencias dev duplicadas eliminadas.
- [ ] **Residual:** `variant::update` sigue siendo largo (se extrajo `optional` y se dividió `resolve`); el esquema sigue duplicado entre `state.rs` y el fixture (decisión de contrato pendiente).

Verificación final: `cargo fmt --check`, `cargo clippy --all-targets -D warnings`, `cargo test` (11 unitarios + 5 concurrencia + 114 golden) y `cargo audit`, todo en verde.
