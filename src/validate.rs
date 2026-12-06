//! Validadores de campos del contrato.
//!
//! Cada función devuelve el valor normalizado o un [`FieldError`] con el
//! `code` que el golden set declara para ese campo.

use serde_json::Value;

use crate::error::FieldError;

/// Nombre de producto o categoría: 1–255 caracteres, sin controles.
pub fn name(value: &Value, field: &str) -> Result<String, FieldError> {
    let Some(text) = value.as_str() else {
        return Err(FieldError::new(
            field,
            "invalid_length",
            "el nombre debe ser texto",
        ));
    };
    let length = text.chars().count();
    if length == 0 || length > 255 {
        return Err(FieldError::new(
            field,
            "invalid_length",
            "el nombre debe tener entre 1 y 255 caracteres",
        ));
    }
    if text.chars().any(char::is_control) {
        return Err(FieldError::new(
            field,
            "invalid_chars",
            "el nombre no admite caracteres de control",
        ));
    }
    Ok(text.to_owned())
}

/// SKU: `^[A-Z][A-Z0-9]*(-[A-Z0-9]+)*$` con 3–64 caracteres.
pub fn sku(value: &Value, field: &str) -> Result<String, FieldError> {
    let Some(text) = value.as_str() else {
        return Err(FieldError::new(
            field,
            "invalid_length",
            "el sku debe ser texto",
        ));
    };
    let length = text.chars().count();
    if !(3..=64).contains(&length) {
        return Err(FieldError::new(
            field,
            "invalid_length",
            "el sku debe tener entre 3 y 64 caracteres",
        ));
    }
    if !sku_format_ok(text) {
        return Err(FieldError::new(
            field,
            "invalid_format",
            "el sku debe ir en mayúsculas, iniciar por letra y separar bloques con un guion",
        ));
    }
    Ok(text.to_owned())
}

fn sku_format_ok(text: &str) -> bool {
    let mut characters = text.chars();
    let Some(first) = characters.next() else {
        return false;
    };
    if !first.is_ascii_uppercase() {
        return false;
    }
    let mut previous_dash = false;
    for character in characters {
        if character == '-' {
            if previous_dash {
                return false;
            }
            previous_dash = true;
        } else if character.is_ascii_uppercase() || character.is_ascii_digit() {
            previous_dash = false;
        } else {
            return false;
        }
    }
    !text.ends_with('-')
}

/// Barcode GTIN-8/12/13/14 con checksum módulo 10.
pub fn barcode(value: &Value, field: &str) -> Result<String, FieldError> {
    let Some(text) = value.as_str() else {
        return Err(FieldError::new(
            field,
            "invalid_barcode",
            "el barcode debe ser texto",
        ));
    };
    let digits = text.as_bytes();
    let valid_length = matches!(digits.len(), 8 | 12 | 13 | 14);
    if !valid_length || !digits.iter().all(u8::is_ascii_digit) || !gtin_checksum_ok(digits) {
        return Err(FieldError::new(
            field,
            "invalid_barcode",
            "el barcode debe ser un GTIN válido",
        ));
    }
    Ok(text.to_owned())
}

fn gtin_checksum_ok(digits: &[u8]) -> bool {
    let Some((&check, body)) = digits.split_last() else {
        return false;
    };
    let mut sum = 0_u32;
    let mut weight = 3_u32;
    for digit in body.iter().rev() {
        sum += u32::from(digit - b'0') * weight;
        weight = if weight == 3 { 1 } else { 3 };
    }
    (10 - sum % 10) % 10 == u32::from(check - b'0')
}

/// Estado de producto: `draft`, `active` o `archived`.
pub fn status(value: &Value, field: &str) -> Result<String, FieldError> {
    match value.as_str() {
        Some(text @ ("draft" | "active" | "archived")) => Ok(text.to_owned()),
        _ => Err(FieldError::new(
            field,
            "invalid_enum",
            "el estado debe ser draft, active o archived",
        )),
    }
}

/// URL de imagen: solo esquemas http y https.
pub fn image_url(value: &Value, field: &str) -> Result<String, FieldError> {
    let Some(text) = value.as_str() else {
        return Err(FieldError::new(
            field,
            "invalid_url",
            "la url debe ser texto",
        ));
    };
    let lower = text.to_ascii_lowercase();
    let host = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"));
    if host.is_none_or(str::is_empty) {
        return Err(FieldError::new(
            field,
            "invalid_url",
            "la url debe usar http o https",
        ));
    }
    Ok(text.to_owned())
}

/// `attrs`: objeto de hasta 64 claves válidas con valores escalares y
/// 16 KiB máximo serializados.
pub fn attrs(value: &Value, field: &str) -> Result<Value, FieldError> {
    let invalid = || FieldError::new(field, "invalid_attrs", "attrs inválidos");
    let Value::Object(map) = value else {
        return Err(invalid());
    };
    if map.len() > 64 {
        return Err(invalid());
    }
    for (key, entry) in map {
        if !attrs_key_ok(key)
            || !matches!(
                entry,
                Value::String(_) | Value::Number(_) | Value::Bool(_) | Value::Null
            )
        {
            return Err(invalid());
        }
    }
    let serialized = serde_json::to_vec(value).map_err(|_| invalid())?;
    if serialized.len() > 16 * 1024 {
        return Err(invalid());
    }
    Ok(value.clone())
}

fn attrs_key_ok(key: &str) -> bool {
    let mut characters = key.chars();
    let Some(first) = characters.next() else {
        return false;
    };
    if !first.is_ascii_lowercase() {
        return false;
    }
    let mut length = 1;
    for character in characters {
        if !(character.is_ascii_lowercase() || character.is_ascii_digit() || character == '_') {
            return false;
        }
        length += 1;
    }
    length <= 32
}

/// Número de precio positivo y finito.
pub fn price(value: &Value, field: &str) -> Result<f64, FieldError> {
    let Some(number) = value.as_f64() else {
        return Err(invalid_price(field));
    };
    if !number.is_finite() || number <= 0.0 {
        return Err(invalid_price(field));
    }
    Ok(number)
}

fn invalid_price(field: &str) -> FieldError {
    FieldError::new(
        field,
        "invalid_price",
        "el precio debe ser un entero positivo dentro del rango",
    )
}

/// Convierte a CLP canónico (entero 1..=999 999 999). USD usa la tasa dada
/// con redondeo half-up.
pub fn canonical_price(
    price: f64,
    currency: &str,
    usd_rate: Option<f64>,
    field: &str,
) -> Result<i64, FieldError> {
    let clp = match currency {
        "CLP" => {
            if price.fract() != 0.0 {
                return Err(invalid_price(field));
            }
            price
        }
        "USD" => {
            let Some(rate) = usd_rate else {
                return Err(invalid_price(field));
            };
            (price * rate).round()
        }
        _ => return Err(invalid_price(field)),
    };
    if !clp.is_finite() || !(1.0..=999_999_999.0).contains(&clp) {
        return Err(invalid_price(field));
    }
    Ok(clp as i64)
}

/// Slug de categoría: minúsculas ASCII, sin acentos, bloques con guion.
pub fn slugify(name: &str) -> String {
    let mut slug = String::new();
    for lowered in name.chars().flat_map(char::to_lowercase) {
        let folded = fold_char(lowered).unwrap_or(lowered);
        if folded.is_ascii_alphanumeric() {
            slug.push(folded);
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    slug.trim_end_matches('-').to_owned()
}

fn fold_char(character: char) -> Option<char> {
    Some(match character {
        'á' | 'à' | 'ä' | 'â' | 'ã' | 'å' | 'ā' => 'a',
        'é' | 'è' | 'ë' | 'ê' | 'ē' => 'e',
        'í' | 'ì' | 'ï' | 'î' | 'ī' => 'i',
        'ó' | 'ò' | 'ö' | 'ô' | 'õ' | 'ō' => 'o',
        'ú' | 'ù' | 'ü' | 'û' | 'ū' => 'u',
        'ñ' => 'n',
        'ç' => 'c',
        'ý' | 'ÿ' => 'y',
        'ø' => 'o',
        'ł' => 'l',
        'đ' => 'd',
        'þ' => 't',
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn slugify_strips_accents_and_punctuation() {
        assert_eq!(slugify("Café Münu"), "cafe-munu");
        assert_eq!(slugify("!!! "), "");
        assert_eq!(slugify("  Hola   Mundo  "), "hola-mundo");
    }

    #[test]
    fn gtin_known_values() {
        assert!(gtin_checksum_ok(b"4006381333931"));
        assert!(gtin_checksum_ok(b"4006381334020"));
        assert!(!gtin_checksum_ok(b"7500000000001"));
    }

    #[test]
    fn sku_rules() {
        assert!(sku(&json!("NS-1"), "sku").is_ok());
        assert!(sku(&json!("NS 1"), "sku").is_err());
        assert!(sku(&json!("NS--1"), "sku").is_err());
        assert!(sku(&json!("ns-1"), "sku").is_err());
        assert_eq!(sku(&json!("AB"), "sku").unwrap_err().code, "invalid_length");
    }

    #[test]
    fn attrs_rules() {
        assert!(attrs(&json!({}), "attrs").is_ok());
        assert!(attrs(&json!({ "color": "rojo" }), "attrs").is_ok());
        assert!(attrs(&json!({ "Color": "rojo" }), "attrs").is_err());
        assert!(attrs(&json!({ "color": { "hex": "#fff" } }), "attrs").is_err());
        assert!(attrs(&json!([]), "attrs").is_err());
    }
}
