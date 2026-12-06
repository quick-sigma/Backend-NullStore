//! Utilidades compartidas por los binarios de test (`golden.rs` y `concurrency.rs`).
//!
//! Cada test de integración es un crate distinto: solo usa lo que necesita, por
//! eso se silencia `dead_code` a nivel de módulo.
#![allow(dead_code)]

pub mod assert;
pub mod factories;
pub mod golden;
pub mod harness;
pub mod seeder;
