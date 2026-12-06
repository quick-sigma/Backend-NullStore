//! Runner del golden set.
//!
//! Carga todos los casos de \`test/{productos,categorias,variantes}\`, valida su
//! forma contra \`test/schema/golden.schema.json\`, y ejecuta cada uno contra
//! \`backend::app()\` y una SQLite temporal propia.
//!
//! Un caso termina en rojo cuando falla una aserción de status, cuerpo o base
//! de datos. Que el runner no compile, que un JSON no valide o que el seeder
//! falle es un defecto del golden, no un rojo válido: en ese caso el test
//! también falla, pero se distingue en el reporte.
//!
//! Reporte detallado: \`target/qa/golden-report.json\`.

mod common;

use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

use common::{
    assert::{self, Mismatch},
    golden,
    harness::{self, TestEnv},
    seeder,
};
use serde_json::json;

fn test_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("test")
}

fn report_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target/qa")
        .join("golden-report.json")
}

#[test]
fn golden_cases_validan_contra_el_schema() {
    let root = test_root();
    let schema = golden::load_schema(&root).expect("leer golden.schema.json");
    let errors = golden::validate_all(&root, &schema).expect("cargar casos");
    assert!(
        errors.is_empty(),
        "hay casos que no validan contra golden.schema.json:\n{}",
        errors.join("\n")
    );

    let cases = golden::load_cases(&root).expect("cargar casos");
    assert!(!cases.is_empty(), "el golden set está vacío");

    let mut seen = HashSet::new();
    let duplicates: Vec<_> = cases
        .iter()
        .filter(|loaded| !seen.insert(loaded.case.id.clone()))
        .map(|loaded| format!("{} ({})", loaded.case.id, loaded.file.display()))
        .collect();
    assert!(
        duplicates.is_empty(),
        "ids duplicados en el golden set: {duplicates:?}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn golden_set_completo() {
    let root = test_root();
    let schema = golden::load_schema(&root).expect("leer golden.schema.json");
    let schema_errors = golden::validate_all(&root, &schema).expect("validar casos");
    assert!(
        schema_errors.is_empty(),
        "no se ejecuta un golden inválido:\n{}",
        schema_errors.join("\n")
    );

    let cases = golden::load_cases(&root).expect("cargar casos");
    let total = cases.len();
    let mut report = Vec::with_capacity(total);
    let mut red = 0usize;
    let mut green = 0usize;
    let mut harness_errors = 0usize;

    for loaded in cases {
        let case = &loaded.case;
        let env = TestEnv::new(&case.id).await;
        let mut failures: Vec<Mismatch> = Vec::new();
        let mut observed_status = 0u16;

        match seeder::seed(&env.db, case.given.as_ref()) {
            Err(error) => failures.push(Mismatch::new(
                "given",
                "el seeder aplica el given",
                format!("{error} ({})", loaded.file.display()),
            )),
            Ok(()) => {
                let response = harness::send(env.router(), &case.request).await;
                observed_status = response.status;
                failures.extend(assert::check(&case.expect, &response, &env.db));

                for (index, step) in case.then.iter().enumerate() {
                    let step_response = harness::send(env.router(), &step.request).await;
                    for failure in assert::check(&step.expect, &step_response, &env.db) {
                        failures.push(Mismatch::new(
                            format!("then[{index}].{}", failure.expectation),
                            failure.expected,
                            failure.actual,
                        ));
                    }
                }
            }
        }

        let classification = if failures.is_empty() {
            green += 1;
            "verde"
        } else if failures
            .iter()
            .any(|failure| failure.expectation == "given")
        {
            harness_errors += 1;
            "error_de_harness"
        } else if observed_status == 404 && case.expect.status != 404 {
            red += 1;
            "rojo_ruta_ausente"
        } else {
            red += 1;
            "rojo_correcto"
        };

        println!(
            "[{classification:<17}] {:<5} esperado {:<3} obtenido {:<3} {}",
            case.id, case.expect.status, observed_status, case.description
        );

        report.push(json!({
            "id": case.id,
            "folder": loaded.folder,
            "file": loaded.file.display().to_string(),
            "description": case.description,
            "expected": assert::describe_expect(&case.expect),
            "status_expected": case.expect.status,
            "status_observed": observed_status,
            "classification": classification,
            "failures": failures.iter().map(|failure| json!({
                "expectation": failure.expectation,
                "expected": failure.expected,
                "actual": failure.actual,
            })).collect::<Vec<_>>(),
            "db": env.db.snapshot(),
        }));

        drop(env);
    }

    let path = report_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("crear target/qa");
    }
    let payload = json!({
        "total": total,
        "verde": green,
        "rojo": red,
        "error_de_harness": harness_errors,
        "cases": report,
    });
    fs::write(
        &path,
        serde_json::to_vec_pretty(&payload).expect("serializar reporte"),
    )
    .expect("escribir reporte");

    assert!(
        harness_errors == 0,
        "{harness_errors} casos fallaron por el harness/seeder (no es un rojo válido). \
         Reporte: {}",
        path.display()
    );
    assert!(
        red == 0,
        "{red} de {total} casos en rojo ({green} verdes). \
         Detalle por caso en {}",
        path.display()
    );
}
