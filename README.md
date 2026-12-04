# Backend — Tienda

API REST construida con [Axum](https://github.com/tokio-rs/axum) y documentada con OpenAPI mediante [utoipa](https://github.com/juhaku/utoipa) y Swagger UI.

## Stack inicial

| Componente           | Versión | Rol                                                    |
| -------------------- | ------- | ------------------------------------------------------ |
| Rust (edition 2024)  | 1.88+   | Lenguaje y toolchain de Cargo                          |
| [Axum](https://github.com/tokio-rs/axum) | 0.8 | Framework HTTP y router                                |
| [Tokio](https://tokio.rs) | 1  | Runtime asíncrono y servidor TCP                       |
| [Serde](https://serde.rs) | 1   | Serialización/deserialización JSON                     |
| [utoipa](https://github.com/juhaku/utoipa) | 6 | Generación de la especificación OpenAPI desde el código |
| [utoipa-swagger-ui](https://github.com/juhaku/utoipa) | 10 | Interfaz Swagger UI servida por la API        |
| [tracing](https://github.com/tokio-rs/tracing) | 0.1 | Logs estructurados del servidor                  |
| [tracing-subscriber](https://github.com/tokio-rs/tracing) | 0.3 | Configuración de logs vía `RUST_LOG`     |

Dependencias de desarrollo: `http-body-util`, `serde_json` y `tower` (pruebas de los handlers sin levantar el servidor).

## Estructura

```text
src/
├── main.rs          # Arranque: logs, Swagger UI, listener y puerto
├── lib.rs           # Router, documento OpenAPI y app reutilizable
└── routes/
    ├── mod.rs
    └── health.rs    # GET /health y su prueba
```

El binario y la librería están separados: `app()` construye el router sin efectos secundarios, lo que permite montarlo en Swagger UI y probarlo directamente.

## Requisitos

- Rust 1.88 o superior.

## Ejecutar

```bash
cargo run
```

El servidor escucha por defecto en `http://0.0.0.0:3000`. Puedes cambiar el puerto con la variable de entorno `PORT`:

```bash
PORT=8080 cargo run
```

Los logs se controlan con `RUST_LOG` (por defecto `backend=info`):

```bash
RUST_LOG=debug cargo run
```

## Endpoints

| Método | Ruta                     | Descripción                          |
| ------ | ------------------------ | ------------------------------------ |
| GET    | `/health`                | Estado del servicio                  |
| GET    | `/swagger-ui`            | Interfaz de Swagger UI               |
| GET    | `/api-docs/openapi.json` | Especificación OpenAPI en formato JSON |

Ejemplo de respuesta de `GET /health`:

```json
{
  "status": "ok",
  "service": "backend",
  "version": "0.1.0"
}
```

## Pruebas

```bash
cargo test
```
