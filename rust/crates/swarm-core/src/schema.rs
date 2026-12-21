//! Minimal JSON Schema subset validator (mirrors the Python reference).
//!
//! Supported keywords: type, const, enum, required, properties,
//! additionalProperties, items, minItems, maxItems, minLength, maxLength,
//! pattern. Annotation keywords are ignored. Unknown keywords are reported so
//! the contracts cannot drift silently.

use serde_json::Value;

const ANNOTATIONS: &[&str] = &["$schema", "$id", "title", "description", "default"];
const SUPPORTED: &[&str] = &[
    "type",
    "const",
    "enum",
    "required",
    "properties",
    "additionalProperties",
    "items",
    "minItems",
    "maxItems",
    "minLength",
    "maxLength",
    "pattern",
];

pub fn validate(instance: &Value, schema: &Value) -> Vec<String> {
    let mut errors = Vec::new();
    validate_at(instance, schema, "$", &mut errors);
    errors
}

fn type_name(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(number) => {
            if number.is_i64() || number.is_u64() || number.is_f64() {
                if number.is_i64() || number.is_u64() {
                    "integer"
                } else {
                    "number"
                }
            } else {
                "number"
            }
        }
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn matches_type(value: &Value, expected: &str) -> bool {
    let actual = type_name(value);
    if expected == "number" {
        return actual == "number" || actual == "integer";
    }
    actual == expected
}

fn pattern_matches(pattern: &str, text: &str) -> Option<bool> {
    // The schemas in this repository use a small fixed set of anchored patterns.
    match pattern {
        "^https?://" => Some(text.starts_with("http://") || text.starts_with("https://")),
        "^[a-z][a-z0-9-]{1,47}$" => Some(matches_id(text, 1, 47, false)),
        "^[a-z0-9][a-z0-9-]{0,47}$" => Some(matches_id(text, 0, 47, true)),
        "^[a-z0-9][a-z0-9-]{0,31}$" => Some(matches_id(text, 0, 31, true)),
        _ => None,
    }
}

fn matches_id(text: &str, min_tail: usize, max_tail: usize, digit_first: bool) -> bool {
    let mut chars = text.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    let first_ok = if digit_first {
        first.is_ascii_lowercase() || first.is_ascii_digit()
    } else {
        first.is_ascii_lowercase()
    };
    if !first_ok {
        return false;
    }
    let tail: Vec<char> = chars.collect();
    if tail.len() < min_tail || tail.len() > max_tail {
        return false;
    }
    tail.iter()
        .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || *ch == '-')
}

fn validate_at(instance: &Value, schema: &Value, path: &str, errors: &mut Vec<String>) {
    let Some(schema) = schema.as_object() else {
        errors.push(format!("{path}: schema node is not an object"));
        return;
    };

    for key in schema.keys() {
        if !SUPPORTED.contains(&key.as_str()) && !ANNOTATIONS.contains(&key.as_str()) {
            errors.push(format!("{path}: unsupported schema keyword {key:?}"));
        }
    }

    if let Some(expected) = schema.get("type") {
        let options: Vec<&str> = match expected {
            Value::String(text) => vec![text.as_str()],
            Value::Array(items) => items.iter().filter_map(Value::as_str).collect(),
            _ => {
                errors.push(format!("{path}: schema 'type' is invalid"));
                Vec::new()
            }
        };
        if !options.is_empty() && !options.iter().any(|option| matches_type(instance, option)) {
            errors.push(format!(
                "{path}: expected {}, got {}",
                options.join(" or "),
                type_name(instance)
            ));
            return;
        }
    }

    if let Some(expected) = schema.get("const") {
        if instance != expected {
            errors.push(format!("{path}: must be {expected}"));
        }
    }

    if let Some(Value::Array(allowed)) = schema.get("enum") {
        if !allowed.iter().any(|item| item == instance) {
            let listing = allowed
                .iter()
                .map(|item| item.to_string())
                .collect::<Vec<_>>()
                .join(", ");
            errors.push(format!("{path}: must be one of {listing}; got {instance}"));
        }
    }

    if let Some(text) = instance.as_str() {
        if let Some(min) = schema.get("minLength").and_then(Value::as_u64) {
            if (text.chars().count() as u64) < min {
                errors.push(format!("{path}: must be at least {min} characters"));
            }
        }
        if let Some(max) = schema.get("maxLength").and_then(Value::as_u64) {
            let len = text.chars().count() as u64;
            if len > max {
                errors.push(format!(
                    "{path}: must be at most {max} characters (got {len})"
                ));
            }
        }
        if let Some(pattern) = schema.get("pattern").and_then(Value::as_str) {
            match pattern_matches(pattern, text) {
                Some(true) => {}
                Some(false) => {
                    errors.push(format!("{path}: does not match pattern {pattern:?}"));
                }
                None => errors.push(format!("{path}: unsupported schema pattern {pattern:?}")),
            }
        }
    }

    if let Some(items) = instance.as_array() {
        if let Some(min) = schema.get("minItems").and_then(Value::as_u64) {
            if (items.len() as u64) < min {
                errors.push(format!("{path}: must have at least {min} item(s)"));
            }
        }
        if let Some(max) = schema.get("maxItems").and_then(Value::as_u64) {
            if (items.len() as u64) > max {
                errors.push(format!(
                    "{path}: must have at most {max} item(s) (got {})",
                    items.len()
                ));
            }
        }
        if let Some(item_schema) = schema.get("items") {
            for (index, item) in items.iter().enumerate() {
                validate_at(item, item_schema, &format!("{path}[{index}]"), errors);
            }
        }
    }

    if let Some(object) = instance.as_object() {
        if let Some(Value::Array(required)) = schema.get("required") {
            for key in required.iter().filter_map(Value::as_str) {
                if !object.contains_key(key) {
                    errors.push(format!("{path}: missing required field {key:?}"));
                }
            }
        }
        if let Some(Value::Object(properties)) = schema.get("properties") {
            for (key, value) in object {
                if let Some(property_schema) = properties.get(key) {
                    validate_at(value, property_schema, &format!("{path}.{key}"), errors);
                } else {
                    match schema.get("additionalProperties") {
                        Some(Value::Bool(false)) => {
                            errors.push(format!("{path}: unknown field {key:?}"));
                        }
                        Some(additional @ Value::Object(_)) => {
                            validate_at(value, additional, &format!("{path}.{key}"), errors);
                        }
                        _ => {}
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn checks_types_and_fields() {
        let schema = json!({
            "type": "object",
            "required": ["a"],
            "additionalProperties": false,
            "properties": { "a": { "type": "string", "minLength": 2, "pattern": "^[a-z][a-z0-9-]{1,47}$" } }
        });
        assert!(validate(&json!({"a": "ok"}), &schema).is_empty());
        let errors = validate(&json!({"a": "x", "b": 1}), &schema);
        assert!(errors.iter().any(|e| e.contains("at least 2")));
        assert!(errors.iter().any(|e| e.contains("unknown field \"b\"")));
    }

    #[test]
    fn supports_union_types_and_arrays() {
        let schema = json!({ "type": ["object", "null"] });
        assert!(validate(&Value::Null, &schema).is_empty());
        assert!(validate(&json!({}), &schema).is_empty());
        assert!(!validate(&json!("x"), &schema).is_empty());

        let schema = json!({ "type": "array", "minItems": 1, "maxItems": 2, "items": { "enum": ["a", "b"] } });
        assert!(validate(&json!(["a", "b"]), &schema).is_empty());
        assert!(!validate(&json!([]), &schema).is_empty());
        assert!(!validate(&json!(["a", "c"]), &schema).is_empty());
    }

    #[test]
    fn unknown_schema_keyword_is_an_error() {
        let errors = validate(&json!({}), &json!({ "type": "object", "oneOf": [] }));
        assert!(errors.iter().any(|e| e.contains("unsupported schema keyword")));
    }
}
