//! Modelo, carga y validación del golden set.
//!
//! Un caso es un archivo JSON en \`test/productos\`, \`test/categorias\` o
//! \`test/variantes\`. Este módulo solo lo lee y comprueba su forma contra
//! \`test/schema/golden.schema.json\`; no ejecuta nada.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

use regex::Regex;
use serde::Deserialize;
use serde_json::Value;

/// Petición HTTP declarada por un caso.
#[derive(Debug, Clone, Deserialize)]
pub struct RequestSpec {
    pub method: String,
    pub path: String,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default)]
    pub body: Option<Value>,
    #[serde(default)]
    pub body_raw: Option<String>,
    #[serde(default)]
    pub pad: Option<Pad>,
}

/// Relleno determinista para probar cuerpos grandes sin escribir megabytes a mano.
#[derive(Debug, Clone, Deserialize)]
pub struct Pad {
    pub field: String,
    pub bytes: usize,
}

/// Resultado esperado de una petición.
#[derive(Debug, Clone, Deserialize)]
pub struct Expect {
    pub status: u16,
    #[serde(default)]
    pub body: Option<Value>,
    #[serde(default)]
    pub db: BTreeMap<String, i64>,
    #[serde(default)]
    pub db_rows: BTreeMap<String, Vec<Value>>,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
}

/// Paso adicional del mismo caso (por ejemplo, comprobar el 404 tras un DELETE).
#[derive(Debug, Clone, Deserialize)]
pub struct Step {
    pub request: RequestSpec,
    pub expect: Expect,
}

/// Un caso del golden set.
#[derive(Debug, Clone, Deserialize)]
pub struct Case {
    pub id: String,
    pub description: String,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub given: Option<Value>,
    pub request: RequestSpec,
    #[serde(default)]
    pub then: Vec<Step>,
    pub expect: Expect,
}

/// Caso cargado desde disco.
#[derive(Debug, Clone)]
pub struct LoadedCase {
    pub file: PathBuf,
    pub folder: String,
    pub case: Case,
}

/// Carpetas del golden set y prefijo de id exigido.
pub const FOLDERS: [(&str, &str); 3] =
    [("productos", "P"), ("categorias", "C"), ("variantes", "V")];

/// Carga y ordena todos los casos de \`test/\`.
pub fn load_cases(test_root: &Path) -> Result<Vec<LoadedCase>, String> {
    let mut loaded = Vec::new();
    for (folder, prefix) in FOLDERS {
        let dir = test_root.join(folder);
        let mut entries: Vec<PathBuf> = fs::read_dir(&dir)
            .map_err(|e| format!("leer {}: {e}", dir.display()))?
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
            .collect();
        entries.sort();

        for file in entries {
            let text =
                fs::read_to_string(&file).map_err(|e| format!("leer {}: {e}", file.display()))?;
            let raw: Value = serde_json::from_str(&text)
                .map_err(|e| format!("{}: JSON inválido: {e}", file.display()))?;
            let case: Case = serde_json::from_value(raw.clone())
                .map_err(|e| format!("{}: forma inválida: {e}", file.display()))?;
            if !case.id.starts_with(prefix) {
                return Err(format!(
                    "{}: el id {} debe empezar por {prefix} en la carpeta {folder}",
                    file.display(),
                    case.id
                ));
            }
            loaded.push(LoadedCase {
                file,
                folder: folder.to_owned(),
                case,
            });
        }
    }
    Ok(loaded)
}

/// Lee el JSON Schema del golden.
pub fn load_schema(test_root: &Path) -> Result<Value, String> {
    let path = test_root.join("schema/golden.schema.json");
    let text = fs::read_to_string(&path).map_err(|e| format!("leer {}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: JSON inválido: {e}", path.display()))
}

/// Valida cada caso contra el schema. Devuelve los errores con archivo.
pub fn validate_all(test_root: &Path, schema: &Value) -> Result<Vec<String>, String> {
    let mut errors = Vec::new();
    for loaded in load_cases(test_root)? {
        let raw: Value = serde_json::from_str(
            &fs::read_to_string(&loaded.file)
                .map_err(|e| format!("leer {}: {e}", loaded.file.display()))?,
        )
        .map_err(|e| format!("{}: JSON inválido: {e}", loaded.file.display()))?;
        for error in Validator::new(schema).validate(&raw) {
            errors.push(format!("{}: {error}", loaded.file.display()));
        }
    }
    Ok(errors)
}

/// Validador del subconjunto de JSON Schema que usa \`golden.schema.json\`.
///
/// Soporta: \`$ref\` local, \`type\`, \`required\`, \`properties\`,
/// \`additionalProperties\`, \`enum\`, \`pattern\`, \`min/maxLength\`,
/// \`minimum/maximum/exclusiveMinimum/exclusiveMaximum\`, \`items\`,
/// \`min/maxItems\`, \`allOf\`, \`anyOf\`, \`oneOf\` y \`not\`.
pub struct Validator<'a> {
    root: &'a Value,
}

impl<'a> Validator<'a> {
    pub fn new(root: &'a Value) -> Self {
        Self { root }
    }

    pub fn validate(&self, instance: &Value) -> Vec<String> {
        let mut errors = Vec::new();
        self.walk(self.root, instance, "$", &mut errors);
        errors
    }

    fn check(&self, schema: &Value, instance: &Value) -> Vec<String> {
        let mut errors = Vec::new();
        self.walk(schema, instance, "$", &mut errors);
        errors
    }

    fn walk(&self, schema: &Value, instance: &Value, path: &str, errors: &mut Vec<String>) {
        let Value::Object(schema) = schema else {
            return;
        };

        if let Some(reference) = schema.get("$ref").and_then(Value::as_str) {
            match self.resolve(reference) {
                Some(target) => self.walk(target, instance, path, errors),
                None => errors.push(format!("{path}: referencia no resuelta {reference}")),
            }
            return;
        }

        if let Some(Value::Array(all)) = schema.get("allOf") {
            for sub in all {
                self.walk(sub, instance, path, errors);
            }
        }
        if let Some(Value::Array(options)) = schema.get("anyOf")
            && !options
                .iter()
                .any(|option| self.check(option, instance).is_empty())
        {
            errors.push(format!("{path}: no cumple ninguna alternativa de anyOf"));
        }
        if let Some(Value::Array(options)) = schema.get("oneOf") {
            let passing = options
                .iter()
                .filter(|option| self.check(option, instance).is_empty())
                .count();
            if passing != 1 {
                errors.push(format!(
                    "{path}: se esperaba exactamente una alternativa de oneOf, cumplen {passing}"
                ));
            }
        }
        if let Some(negated) = schema.get("not")
            && self.check(negated, instance).is_empty()
        {
            errors.push(format!("{path}: cumple un esquema que debía incumplir"));
        }

        if let Some(kind) = schema.get("type")
            && !type_matches(kind, instance)
        {
            errors.push(format!(
                "{path}: se esperaba tipo {kind}, llegó {}",
                kind_of(instance)
            ));
            return;
        }

        if let Value::Object(map) = instance {
            if let Some(Value::Array(required)) = schema.get("required") {
                for key in required.iter().filter_map(Value::as_str) {
                    if !map.contains_key(key) {
                        errors.push(format!("{path}: falta la clave obligatoria {key}"));
                    }
                }
            }

            let properties = schema.get("properties").and_then(Value::as_object);
            if let Some(properties) = properties {
                for (key, sub) in properties {
                    if let Some(value) = map.get(key) {
                        self.walk(sub, value, &format!("{path}.{key}"), errors);
                    }
                }
            }

            if let Some(additional) = schema.get("additionalProperties") {
                let known: BTreeSet<&str> = properties
                    .map(|properties| properties.keys().map(String::as_str).collect())
                    .unwrap_or_default();
                for (key, value) in map {
                    if known.contains(key.as_str()) {
                        continue;
                    }
                    match additional {
                        Value::Bool(false) => {
                            errors.push(format!("{path}: propiedad no permitida {key}"));
                        }
                        Value::Bool(true) => {}
                        sub => self.walk(sub, value, &format!("{path}.{key}"), errors),
                    }
                }
            }

            if let Some(Value::Array(values)) = schema.get("enum")
                && !values.contains(instance)
            {
                errors.push(format!("{path}: valor {instance} fuera del enum"));
            }
        }

        if let Value::String(text) = instance {
            if let Some(Value::String(pattern)) = schema.get("pattern") {
                match Regex::new(pattern) {
                    Ok(regex) if !regex.is_match(text) => {
                        errors.push(format!("{path}: {text:?} no casa con el patrón {pattern}"));
                    }
                    Ok(_) => {}
                    Err(e) => errors.push(format!("{path}: patrón inválido {pattern}: {e}")),
                }
            }
            let length = text.chars().count() as f64;
            check_bound(schema, "minLength", length, path, errors, |limit, value| {
                value >= limit
            });
            check_bound(schema, "maxLength", length, path, errors, |limit, value| {
                value <= limit
            });
        }

        if let Some(number) = instance.as_f64() {
            check_bound(schema, "minimum", number, path, errors, |limit, value| {
                value >= limit
            });
            check_bound(schema, "maximum", number, path, errors, |limit, value| {
                value <= limit
            });
            check_bound(
                schema,
                "exclusiveMinimum",
                number,
                path,
                errors,
                |limit, value| value > limit,
            );
            check_bound(
                schema,
                "exclusiveMaximum",
                number,
                path,
                errors,
                |limit, value| value < limit,
            );
        }

        if let Value::Array(items) = instance {
            if let Some(min) = schema.get("minItems").and_then(Value::as_u64)
                && (items.len() as u64) < min
            {
                errors.push(format!(
                    "{path}: {min} elementos mínimos, llegaron {}",
                    items.len()
                ));
            }
            if let Some(max) = schema.get("maxItems").and_then(Value::as_u64)
                && (items.len() as u64) > max
            {
                errors.push(format!(
                    "{path}: {max} elementos máximos, llegaron {}",
                    items.len()
                ));
            }
            if let Some(sub) = schema.get("items") {
                for (index, value) in items.iter().enumerate() {
                    self.walk(sub, value, &format!("{path}[{index}]"), errors);
                }
            }
        }
    }

    fn resolve(&self, reference: &str) -> Option<&'a Value> {
        let pointer = reference.strip_prefix('#')?;
        if pointer.is_empty() {
            return Some(self.root);
        }
        let pointer = pointer.strip_prefix('/')?;
        let mut current = self.root;
        for token in pointer.split('/') {
            let token = token.replace("~1", "/").replace("~0", "~");
            current = current.get(token.as_str())?;
        }
        Some(current)
    }
}

fn check_bound(
    schema: &serde_json::Map<String, Value>,
    key: &str,
    value: f64,
    path: &str,
    errors: &mut Vec<String>,
    compare: impl Fn(f64, f64) -> bool,
) {
    let Some(limit) = schema.get(key).and_then(Value::as_f64) else {
        return;
    };
    if !compare(limit, value) {
        errors.push(format!("{path}: {value} no cumple {key}={limit}"));
    }
}

fn type_matches(kind: &Value, instance: &Value) -> bool {
    match kind {
        Value::String(kind) => one_type_matches(kind, instance),
        Value::Array(kinds) => kinds
            .iter()
            .filter_map(Value::as_str)
            .any(|kind| one_type_matches(kind, instance)),
        _ => true,
    }
}

fn one_type_matches(kind: &str, instance: &Value) -> bool {
    match kind {
        "object" => instance.is_object(),
        "array" => instance.is_array(),
        "string" => instance.is_string(),
        "number" => instance.is_number(),
        "integer" => instance.as_i64().is_some() || instance.as_u64().is_some(),
        "boolean" => instance.is_boolean(),
        "null" => instance.is_null(),
        _ => true,
    }
}

fn kind_of(instance: &Value) -> &'static str {
    match instance {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}
