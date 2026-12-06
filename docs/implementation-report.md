# Implementación del backend de catálogo — metodología, issues y resultados

**Fecha:** 2026-12-06
**Repositorio:** `quick-sigma/Backend-NullStore`
**Rama:** `main`
**Commit base:** `42cb5e2` (Backend inicial con Axum, Swagger y health)
**Alcance:** CRUD de productos, categorías y variantes sobre SQLite, más el endurecimiento de calidad derivado de la auditoría.

---

## 1. Metodología

### 1.1 Auditoría de calidad (skill `quality-review`)

Sobre el árbol de trabajo (`git status` / `git diff`) se ejecutaron, en orden:

| Paso | Herramienta | Resultado |
|---|---|---|
| Formato | `cargo fmt -- --check` | limpio |
| Lints | `cargo clippy --all-targets -- -D warnings` | limpio |
| Patrones AST | `ast-grep` (patrones de `unwrap`, `expect`, `panic!`) | solo tests y envoltorios de arranque documentados |
| Métricas | MCP `static-analysis` (complejidad, nesting, MI) | hotspots en `variant.rs` y `product.rs` |
| Referencias | `synrag` | colección vacía en el entorno; sin análisis de radio de impacto |
| Pruebas | `cargo test --no-fail-fast` | golden 114, concurrencia 5, unitarios 11 |
| Dependencias | `cargo audit` (RustSec) | 1 advisory inicial |

### 1.2 Simulación de carga

- Build **release** para no medir el perfil de depuración.
- SQLite **en archivo**, sembrada con 1 categoría, **50 productos y 150 variantes**.
- Generador: **`autocannon` 9** con **500 conexiones concurrentes**, 10 s por escenario (5 s con 1 conexión).
- Muestreo cada 0,5 s de **CPU, hilos y RSS** del proceso servidor leyendo `/proc/<pid>/{stat,status}`.
- Escenarios: `/health` (baseline sin BD), `GET /products/1`, `GET /products?limit=100`, `GET /categories/1/tree` y `PATCH /products/1`.
- Línea base de motor: las mismas consultas del detalle de producto ejecutadas directamente sobre la misma SQLite en una conexión.

**Advertencias:** el generador de carga corre en la misma máquina de 8 núcleos; 500 conexiones sin tiempo de pensamiento es el peor caso; la línea base directa usa el build de SQLite de Python y sirve como orden de magnitud.

---

## 2. Issues encontrados

| ID | Severidad | Hallazgo | Causa raíz | Estado |
|---|---|---|---|---|
| Q-01 | P0 | 13 casos golden en rojo | `assert.rs` solo interpretaba placeholders en objeto; los casos usan cadena (`"$id"`, `"$rfc3339"`) | Resuelto: ambas formas aceptadas |
| Q-02 | P0 | `C02` esperaba 201 y recibía 422 | `$ref` solo se resolvía en `given`; el harness enviaba el objeto tal cual | Resuelto: `C02` usa `parent_id: 1` |
| SEC-01 | P1 | `RUSTSEC-2026-0459` (6.8 media) | `libsqlite3-sys 0.30.1` vía `rusqlite 0.32.1` | Resuelto: `rusqlite 0.43` / `libsqlite3-sys 0.40` |
| PERF-01 | P2 | Throughput de BD plano y 521 hilos con 500 conexiones | Una única `Mutex<Connection>` serializaba todo el dominio y `spawn_blocking` aparcaba un hilo por petición | Resuelto: pool de lectores + escritor único + semáforos + WAL |
| PERF-02 | P2 | Listado de productos con N+1 | `load_product` por cada fila del listado | Resuelto: carga en lote de productos, imágenes y variantes |
| ROB-01 | P2 | `expect`/`panic!` al arrancar | `state::connect` no devolvía error | Mitigado: `try_app()`/`try_connect()`; `app()`/`connect()` quedan documentados como envoltorios |
| ROB-02 | P2 | RFC 3339 laxo | No validaba hora/minuto/segundo, días por mes ni offset | Resuelto: rangos, bisiestos y tests unitarios |
| MNT-01 | P3 | Funciones largas y muy anidadas | `variant::update` (~207 líneas), `resolve` (nesting 9) | Parcial: `resolve` dividido y helper `optional` extraído |
| MNT-02 | P3 | Dependencias dev duplicadas | `rusqlite` y `serde_json` en `[dependencies]` y `[dev-dependencies]` | Resuelto: entradas dev eliminadas |
| MNT-03 | P3 | Esquema duplicado | `state.rs` repite `test/schema/database.sql` | Abierto: decisión de contrato (migraciones propias vs. fixture) |
| MNT-04 | P3 | `attrs` corrupto se silenciaba | `unwrap_or_else(|_| json!({}))` | Resuelto: warning con `variant_id` |
| DOC-01 | P3 | OpenAPI declaraba `serde_json::Value` | Respuestas sin tipar | Resuelto: `ToSchema` + `no_recursion` en `VariantView.children` |
| DOC-02 | P3 | `tracing::error!(message, ...)` | `message` se registraba como campo | Resuelto: `tracing::error!("{message}")` |

---

## 3. Resultados

### 3.1 Suite de pruebas

| Suite | Resultado |
|---|---|
| `cargo test --lib` | 11/11 verdes |
| `cargo test --test concurrency` | 5/5 verdes |
| `cargo test --test golden` | 114/114 verdes (2 tests del runner) |
| `cargo clippy --all-targets -- -D warnings` | limpio |
| `cargo fmt -- --check` | limpio |
| `cargo audit` | sin vulnerabilidades |

### 3.2 Carga antes / después (500 conexiones, SQLite en archivo)

| Escenario | rps antes → después | p99 antes → después | Hilos máx antes → después |
|---|---:|---:|---:|
| `GET /health` | 21 225 → 25 905 | 39 → 58 ms | 10 → 9 |
| `GET /products/1` · 1 conexión | 6 171 → 4 655 | ~0 → 1 ms | 11 → 12 |
| `GET /products/1` · 50 | 5 624 → 14 315 | 31 → 13 ms | 93 → 45 |
| `GET /products/1` · 500 | 7 109 → 8 985 | 282 → 163 ms | **521 → 45** |
| `GET /products?limit=100` · 500 | 746 → 1 440 | 1 785 → 780 ms | **521 → 45** |
| `GET /categories/1/tree` · 500 | 6 298 → 7 378 | 399 → 142 ms | **521 → 45** |
| `PATCH /products/1` · 500 | 5 536 → 3 437 / 7 106 | 265 → 171–475 ms | **521 → 13–45** |

**Lectura:** las lecturas concurrentes escalan (2–2,5×) y el p99 baja; el hilo máximo cae de 521 a ≤45. Las escrituras siguen serializadas por el escritor único de SQLite y su varianza es alta. El motor SQLite no estaba saturado: la línea base directa da ~24 000 lecturas/s en una conexión, mientras el servidor original se estancaba en ~7 000 por la serialización en proceso.

---

## 4. Decisiones de diseño

- **No debilitar el contrato:** las correcciones del golden ajustaron el harness y una referencia del caso, sin tocar expectativas de comportamiento.
- **Pool de lectores = núcleos disponibles** (máx. 16), **un escritor único**: conserva la atomicidad del dominio (unicidad de SKU, ciclos, transacciones) y paraleliza lecturas.
- **WAL** para permitir lectores concurrentes con el escritor.
- **Semáforos** antes de `spawn_blocking` para no crear un hilo por petición en cola.
- **`synchronous` se dejó en su valor por defecto (FULL)**: no se cambió durabilidad sin decisión explícita.
- En memoria (`DATABASE_URL` ausente) se mantiene una sola conexión: conexiones `:memory:` separadas no comparten datos.

## 5. Pendientes

- Refactorizar `variant::update` en helpers por campo.
- Unificar el esquema en una sola fuente (migraciones propias y que el fixture las refleje).
- Marcar `docs/qa-red-report.md` como histórico o actualizarlo.
- Si se necesita más rendimiento de escritura: evaluar `synchronous=NORMAL` en WAL o encolado por lotes (implica decidir durabilidad).
- Si el listado sigue siendo el límite: respuesta más ligera o paginación por keyset.

## 6. Reproducción

```bash
cargo fmt -- --check
cargo clippy --all-targets -- -D warnings
cargo test --no-fail-fast
cargo audit

# Carga (requiere autocannon):
cargo build --release
DATABASE_URL=sqlite:///tmp/tienda.sqlite PORT=3100 target/release/backend
npx autocannon -c 500 -d 10 http://127.0.0.1:3100/products/1
```

Documentos relacionados: `docs/quality-review-report.md`, `docs/golden-harness-notes.md`, `docs/qa-red-report.md`.
