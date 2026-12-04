# 002 — Backend con Axum, Swagger y health

**Fecha:** 2026-12-04

## Prompt de entrada

> Crea una carpeta llamada backend e inicializa un proyecto de Axum e integra con Swagger y crea un enpoint llamado health

## Resultado

Se creó un proyecto Rust con Axum 0.8, Tokio y Serde. Se integró Swagger mediante utoipa 6 y utoipa-swagger-ui 10: la interfaz está en `/swagger-ui` y la especificación OpenAPI en `/api-docs/openapi.json`.

Se implementó el endpoint `GET /health`, que responde con JSON indicando estado, nombre y versión del servicio. Además se añadieron logs de arranque, configuración del puerto con la variable `PORT`, un `README.md`, `.gitignore` y una prueba automatizada. El resultado se verificó con `cargo build`, `cargo test` y peticiones HTTP reales.
