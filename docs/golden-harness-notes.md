# Notas del harness del golden

> **Estado (2026-12-06): resuelto.** Se aceptaron los placeholders en cadena desde `tests/common/assert.rs` y `C02` pasó a `parent_id: 1`; `cargo test --test golden` queda verde (114/114). El texto siguiente se conserva como registro del diagnóstico.

**Fecha:** 2026-12-06
**Alcance:** resultado de `cargo test --test golden` sobre la implementación del backend, sin modificar ningún test.

## Resultado

```text
total=114  verde=100  rojo=14  error_de_harness=0
```

Los 14 rojos restantes no provienen de comportamiento de la API: provienen de cómo el harness interpreta dos convenciones que los propios casos usan de forma distinta a lo que implementa `tests/common`.

## 1. Placeholders escritos como cadena (13 casos)

`tests/common/assert.rs` → `placeholder_matches` solo reconoce placeholders cuando el valor esperado es un **objeto** de una clave:

```rust
let Value::Object(map) = expected else { return None; };
if map.contains_key("$id") { ... }
if map.contains_key("$rfc3339") { ... }
```

Pero los casos escriben los placeholders como **cadenas**: `"id": "$id"`, `"created_at": "$rfc3339"` (ver por ejemplo `test/productos/P01-crear-minimo-valido.json`). Al comparar `"$id"` contra el entero devuelto, la aserción falla aunque el valor sea correcto (`1`, timestamp RFC 3339 válido, etc.).

Casos afectados: `P01`, `P02`, `P04`, `P09`, `P15`, `P19c`, `C01`, `C03b`, `V01`, `V04d`, `V06`, `V07b`, `V09a`.

En `P19c` la aserción `db_rows.product.updated_at: {"$gt": ...}` sí pasa: el objeto `$gt` sí está soportado. Solo falla `"$rfc3339"` como cadena.

## 2. `$ref` dentro del cuerpo de la petición (1 caso)

`test/categorias/C02-crear-hija.json` envía:

```json
"request": { "body": { "name": "Hija", "parent_id": { "$ref": "cat1" } } }
```

El `$ref` se resuelve únicamente en `given` (`tests/common/seeder.rs`), no en `request`: `tests/common/harness.rs` serializa el cuerpo tal cual. La API recibe un objeto donde espera un id y responde `422`; el caso espera `201` con `parent_id: 1`.

## Correcciones sugeridas (no aplicadas)

No se aplicaron porque el alcance exige no modificar los tests. Cualquiera de estas opciones cerraría los rojos:

1. En `placeholder_matches`, aceptar también cadenas:
   `"$id"` → entero ≥ 1, `"$rfc3339"` → regex RFC 3339, `"$any"` → no nulo.
2. Resolver `$ref` del `request` en el harness antes de enviar (reutilizando los refs del seeder) o cambiar `C02` a `"parent_id": 1`.

## Qué sí está cubierto

Todas las aserciones de comportamiento restantes pasan: status, cuerpo (salvo placeholders), conteos `db`, filas `db_rows`, conflictos, rollbacks, ciclos, árboles, límites, conversión USD/CLP y los 5 casos de concurrencia (`K01`–`K05`).
