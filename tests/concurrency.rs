//! Casos de concurrencia mínima y peticiones simultáneas.
//!
//! No van en el golden JSON porque necesitan varias peticiones en vuelo y
//! aserciones sobre invariantes, no sobre un resultado fijo. Todos usan el
//! mismo \`app()\` y una base temporal del harness.

mod common;

use std::collections::{BTreeMap, HashMap};

use common::{
    factories::{ProductFactory, VariantFactory},
    golden::RequestSpec,
    harness::{self, TempDb, TestEnv},
    seeder,
};
use serde_json::{Value, json};

fn spec(method: &str, path: &str, body: Option<Value>) -> RequestSpec {
    RequestSpec {
        method: method.to_owned(),
        path: path.to_owned(),
        headers: BTreeMap::new(),
        body,
        body_raw: None,
        pad: None,
    }
}

fn seed_category(env: &TestEnv) {
    let given = json!({
        "categories": [{ "ref": "cat", "name": "Raíz", "slug": "raiz" }]
    });
    seeder::seed(&env.db, Some(&given)).expect("sembrar categoría base");
}

fn assert_category_acyclic(db: &TempDb) {
    let conn = db.connect();
    let mut stmt = conn
        .prepare("SELECT id, parent_id FROM category")
        .expect("preparar categorías");
    let pairs: Vec<(i64, Option<i64>)> = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .expect("leer categorías")
        .collect::<Result<_, _>>()
        .expect("leer categorías");
    let parents: HashMap<i64, Option<i64>> = pairs.into_iter().collect();

    for start in parents.keys().copied() {
        let mut current = Some(start);
        let mut steps = 0usize;
        while let Some(id) = current {
            steps += 1;
            assert!(
                steps <= parents.len() + 1,
                "ciclo de categorías detectado al subir desde {start}"
            );
            current = parents.get(&id).copied().flatten();
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn k01_dos_altas_simultaneas_con_el_mismo_sku_dejan_una_fila() {
    let env = TestEnv::new("K01").await;
    seed_category(&env);
    let body = ProductFactory::valid(1).with_sku("NS-K00001").body();

    let request_a = spec("POST", "/products", Some(body.clone()));
    let request_b = spec("POST", "/products", Some(body));
    let (first, second) = tokio::join!(
        harness::send(env.router(), &request_a),
        harness::send(env.router(), &request_b)
    );

    let mut codes = [first.status, second.status];
    codes.sort_unstable();
    assert_eq!(
        codes,
        [201, 409],
        "una creación debe ganar y la otra dar 409; llegaron {codes:?}"
    );
    assert_eq!(
        env.db.table_count("product"),
        1,
        "la unicidad de SKU debe dejar una sola fila"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn k02_ocho_altas_simultaneas_con_el_mismo_sku_solo_crean_una() {
    let env = TestEnv::new("K02").await;
    seed_category(&env);
    let body = ProductFactory::valid(1).with_sku("NS-K00002").body();

    let mut tasks = tokio::task::JoinSet::new();
    for _ in 0..8 {
        let router = env.router().clone();
        let body = body.clone();
        tasks.spawn(async move {
            harness::send(&router, &spec("POST", "/products", Some(body)))
                .await
                .status
        });
    }

    let mut codes = Vec::new();
    while let Some(result) = tasks.join_next().await {
        codes.push(result.expect("la tarea de petición no debe entrar en pánico"));
    }

    let created = codes.iter().filter(|code| **code == 201).count();
    assert_eq!(
        created, 1,
        "exactamente una petición debe crear el producto: {codes:?}"
    );
    assert!(
        codes.iter().all(|code| *code == 201 || *code == 409),
        "las demás deben conflictuar con 409: {codes:?}"
    );
    assert_eq!(env.db.table_count("product"), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn k03_dos_patch_simultaneos_que_formarian_ciclo_dejan_uno_solo() {
    let env = TestEnv::new("K03").await;
    let given = json!({
        "categories": [
            { "ref": "a", "name": "A", "slug": "a" },
            { "ref": "b", "name": "B", "slug": "b" }
        ]
    });
    seeder::seed(&env.db, Some(&given)).expect("sembrar dos raíces");

    let request_a = spec("PATCH", "/categories/1", Some(json!({ "parent_id": 2 })));
    let request_b = spec("PATCH", "/categories/2", Some(json!({ "parent_id": 1 })));
    let (first, second) = tokio::join!(
        harness::send(env.router(), &request_a),
        harness::send(env.router(), &request_b)
    );

    let mut codes = [first.status, second.status];
    codes.sort_unstable();
    assert_eq!(
        codes,
        [200, 422],
        "solo un movimiento puede completarse; el otro formaría ciclo: {codes:?}"
    );
    assert_category_acyclic(&env.db);
    assert_eq!(env.db.table_count("category"), 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn k04_dos_variantes_simultaneas_con_el_mismo_sku_dejan_una() {
    let env = TestEnv::new("K04").await;
    let given = json!({
        "categories": [{ "ref": "cat", "name": "Raíz", "slug": "raiz" }],
        "products": [{
            "ref": "prod",
            "name": "Producto",
            "sku": "NS-K04000",
            "barcode": "4006381333931",
            "brand": "Nullstore",
            "status": "draft",
            "category_id": { "$ref": "cat" }
        }]
    });
    seeder::seed(&env.db, Some(&given)).expect("sembrar producto base");

    let body = VariantFactory::new("NS-K10001").body();
    let request_a = spec("POST", "/products/1/variants", Some(body.clone()));
    let request_b = spec("POST", "/products/1/variants", Some(body));
    let (first, second) = tokio::join!(
        harness::send(env.router(), &request_a),
        harness::send(env.router(), &request_b)
    );

    let mut codes = [first.status, second.status];
    codes.sort_unstable();
    assert_eq!(
        codes,
        [201, 409],
        "el SKU de variante es único: una gana, la otra conflictúa; llegaron {codes:?}"
    );
    assert_eq!(env.db.table_count("variant"), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn k05_dos_productos_simultaneos_con_el_mismo_barcode_son_validos() {
    let env = TestEnv::new("K05").await;
    seed_category(&env);

    let first = ProductFactory::valid(1).with_sku("NS-K05001").body();
    let second = ProductFactory::valid(1).with_sku("NS-K05002").body();
    let request_a = spec("POST", "/products", Some(first));
    let request_b = spec("POST", "/products", Some(second));
    let (a, b) = tokio::join!(
        harness::send(env.router(), &request_a),
        harness::send(env.router(), &request_b)
    );

    assert_eq!(a.status, 201, "el barcode no es único: {:?}", a.body_text);
    assert_eq!(b.status, 201, "el barcode no es único: {:?}", b.body_text);
    assert_eq!(env.db.table_count("product"), 2);
}
