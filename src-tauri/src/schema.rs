//! Untrusted schemas. No network/file resolvers, recursion or backtracking.
use serde_json::Value;

const UNSUPPORTED: &str = "Invalid or unsupported tool schema. Use a bounded, inline JSON Schema.";

fn bounded(node: &Value, depth: usize, patterns: &mut usize) -> bool {
    if depth > 24 {
        return false;
    }
    match node {
        Value::Object(map) => map.iter().all(|(k, v)| {
            if matches!(
                k.as_str(),
                "$ref" | "$dynamicRef" | "$recursiveRef" | "$vocabulary"
            ) {
                return false;
            }
            if k == "pattern" {
                *patterns += 1;
            }
            if k == "patternProperties" {
                *patterns += v.as_object().map_or(0, |p| p.len());
            }
            *patterns <= 16 && bounded(v, depth + 1, patterns)
        }),
        Value::Array(items) => items.iter().all(|v| bounded(v, depth + 1, patterns)),
        _ => true,
    }
}

pub(crate) fn compile(schema: &Value) -> Result<jsonschema::Validator, String> {
    if !schema.is_object() || schema.to_string().len() > 32768 || !bounded(schema, 0, &mut 0) {
        return Err(UNSUPPORTED.into());
    }
    jsonschema::options()
        .with_pattern_options(jsonschema::PatternOptions::regex().size_limit(256 * 1024))
        .build(schema)
        .map_err(|_| UNSUPPORTED.into())
}

pub(crate) fn validate(schema: &Value, value: &Value) -> Result<(), String> {
    if !compile(schema)?.is_valid(value) {
        return Err("The value does not match the tool definition.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn untrusted_schemas_are_inline_bounded_and_non_recursive() {
        for schema in [
            json!({"properties":{"q":{"$ref":"https://example.invalid/data"}}}),
            json!({"$dynamicRef":"file:///example"}),
            json!({"$recursiveRef":"#"}),
            json!({"pattern":"(?=backtracking)"}),
            json!({"allOf":vec![json!({"pattern":"abc"});17]}),
            json!({"description":"a".repeat(32768)}),
        ] {
            assert!(compile(&schema).is_err());
        }
        let nested = (0..25).fold(json!({}), |node, _| json!({"items":node}));
        assert!(compile(&nested).is_err());
    }
}
