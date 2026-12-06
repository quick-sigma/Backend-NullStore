# 003 — Backend del CRUD de catálogo

**Fecha:** 2026-12-06

## Prompt de entrada

> Advertencia: No modifiques para nada los tests.
>
> Implementa el backend. Puedes leer documentación de la db.

## Resultado

Se implementó la API completa de productos, categorías y variantes sobre Axum 0.8 + rusqlite:

- `app()` resuelve la base desde `DATABASE_URL` (`sqlite://<ruta>`), aplica PRAGMAs y un esquema idempotente compatible con el fixture del harness.
- CRUD con validación de campos, sobre JSON de error común, payload máximo de 1 MiB, Content-Type JSON y códigos 400/404/405/409/413/415/422/503.
- Categorías: slug derivado e inmutable con sufijos de colisión, detección de ciclos, árbol recursivo de 1000 niveles y borrado protegido.
- Productos: alta transaccional con imagen, variantes anidadas, métrica 1:1, SKU global producto+variante, conversión USD/CLP con tasa vigente y rollback.
- Variantes: bosque con `ref`/`parent_ref`, límites de 100 nodos y profundidad 20, detección de ciclos, `attrs`, árbol ordenado y borrado protegido.
- OpenAPI/Swagger documenta las 18 operaciones y se conserva `GET /health`.

Verificación (sin modificar tests):

| Suite | Resultado |
|---|---|
| `cargo test --test concurrency` | 5/5 verdes |
| `cargo test --lib` | 9/9 verdes |
| `cargo test --test golden` | 100/114 verdes; 14 rojos por defectos del harness (ver `docs/golden-harness-notes.md`) |
| `cargo clippy --all-targets --all-features -- -D warnings` | limpio |
| `cargo fmt --check` | limpio |
