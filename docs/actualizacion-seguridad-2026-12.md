# Actualización de seguridad — diciembre 2026 (backend)

- **Fecha:** 2026-12-07
- **Alcance:** API del catálogo (`backend`).
- **Estado:** aplicado y verificado.

## Cambio aplicado

| Archivo | Antes | Después | Motivo |
| --- | --- | --- | --- |
| `Cargo.lock` | `serde_json` 1.0.154 | `serde_json` 1.0.157 | `RUSTSEC-2026-0649` y `RUSTSEC-2026-0650`. |

Se ejecutó:

```bash
cargo update -p serde_json
```

`Cargo.toml` no cambió: la dependencia sigue como `serde_json = "1"` y el lockfile fija la versión corregida.

## Motivo

`cargo audit` reportó dos vulnerabilidades en `serde_json` 1.0.154:

- **`RUSTSEC-2026-0649`** — *Deserializing `RawValue` from `Map` skips JSON validation*. Un `RawValue` podía contener fragmentos como `1,"role":"admin"` y alterar el JSON resultante. Es un riesgo de bypass de validación si se usa `RawValue` para claims, roles o campos de autorización.
- **`RUSTSEC-2026-0650`** — *Parsing `Value` from untrusted input can overflow stack*. Un JSON anidado malicioso podía desbordar la pila y abortar el proceso. Es un riesgo de denegación de servicio en endpoints públicos.

La versión 1.0.157 corrige ambos casos.

## Lo que no se cambió

- **`libsqlite3-sys` 0.40.0 / `rusqlite` 0.43.0**: ya incluyen SQLite 3.54.1. `CVE-2026-119375` afecta a SQLite < 3.54.0, así que no aplica.
- **Código del dominio, rutas, modelos y contrato OpenAPI**: sin cambios.
- **rqlite**: la instancia actual es v10.8.1 con SQLite 3.54.1 y `foreign_keys = 1`; no hay actualización de seguridad pendiente. Mantener el puerto 4001 en loopback o red privada, porque rqlite no tiene TLS.
- **Algoritmos criptográficos**: el aviso PQC de diciembre de 2026 afecta a criptografía de clave pública (RSA, ECC, DH, DSA, EdDSA), no a hashes de contraseñas, SHA-256/384/512, HMAC, AES-256 ni tokens de sesión. No hay cambios de algoritmos en este backend.

## Verificación

```bash
cargo audit
# exit code: 0 (146 crates escaneadas)

cargo test
# 11 unit + 5 concurrency + 2 golden = 18 pruebas, todas en verde
```

## Lectura recomendada

El documento principal, con el contexto del aviso criptográfico de diciembre de 2026, la explicación de por qué los hashes no están afectados y las acciones pendientes de TLS/SSH/PQC, vive en el repositorio `Usuarios`:

`Usuarios/docs/actualizacion-seguridad-2026-12.md`

## Referencias

- RustSec `RUSTSEC-2026-0649`: <https://rustsec.org/advisories/RUSTSEC-2026-0649>
- RustSec `RUSTSEC-2026-0650`: <https://rustsec.org/advisories/RUSTSEC-2026-0650>
- RustSec `RUSTSEC-2026-0459` (SQLite): <https://rustsec.org/advisories/RUSTSEC-2026-0459>