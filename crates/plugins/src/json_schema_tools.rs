// SPDX-License-Identifier: MIT
//! Offline schema utilities. A schema is data, never a file, script or remote URL.
use jsonschema::{PatternOptions, Validator};
use serde_json::{json, Map, Value};
use std::{
    collections::HashSet,
    time::{SystemTime, UNIX_EPOCH},
};

fn count(v: &Value, depth: usize, left: &mut usize) -> Result<(), String> {
    if depth > 48 || *left == 0 {
        return Err("JSON is too large or too deeply nested for schema tools".into());
    }
    *left -= 1;
    match v {
        Value::Array(a) => {
            for x in a {
                count(x, depth + 1, left)?
            }
        }
        Value::Object(m) => {
            for x in m.values() {
                count(x, depth + 1, left)?
            }
        }
        _ => (),
    }
    Ok(())
}
// Enumerate *schema* positions only: arbitrary example/enum/const objects are instance data.
fn walk<'a>(
    s: &'a Value,
    root: &'a Value,
    trail: &mut HashSet<usize>,
    budget: &mut usize,
) -> Result<(), String> {
    if *budget == 0 || trail.len() > 32 {
        return Err("Schema reference/branch complexity limit exceeded".into());
    }
    *budget -= 1;
    let address = s as *const _ as usize;
    if !trail.insert(address) {
        return Err("Recursive schema references are not supported in this editor".into());
    }
    if let Some(m) = s.as_object() {
        for key in ["$ref", "$dynamicRef", "$recursiveRef"] {
            if let Some(v) = m.get(key) {
                let r = v.as_str().ok_or("Invalid schema reference")?;
                if key != "$ref" || !r.starts_with("#/") || r.contains('%') {
                    return Err(
                        "Only local, nonrecursive JSON Pointer schema references are supported"
                            .into(),
                    );
                }
                let target = root
                    .pointer(&r[1..])
                    .ok_or("Local schema reference not found")?;
                walk(target, root, trail, budget)?;
            }
        }
        if m.get("$schema").and_then(Value::as_str).is_some_and(|u| {
            !matches!(
                u.trim_end_matches('#'),
                "https://json-schema.org/draft/2020-12/schema"
                    | "https://json-schema.org/draft/2019-09/schema"
                    | "http://json-schema.org/draft-07/schema"
                    | "http://json-schema.org/draft-06/schema"
                    | "http://json-schema.org/draft-04/schema"
            )
        }) {
            return Err("Unsupported schema dialect (no external retrieval)".into());
        }
        if m.get("pattern")
            .and_then(Value::as_str)
            .is_some_and(|p| p.len() > 256)
        {
            return Err("Schema pattern is too long".into());
        }
        for key in [
            "properties",
            "patternProperties",
            "$defs",
            "definitions",
            "dependentSchemas",
            "dependencies",
        ] {
            if let Some(map) = m.get(key).and_then(Value::as_object) {
                for (k, v) in map {
                    if key == "patternProperties" && k.len() > 256 {
                        return Err("Schema property pattern is too long".into());
                    }
                    if !v.is_array() {
                        walk(v, root, trail, budget)?
                    }
                }
            }
        }
        for key in [
            "items",
            "prefixItems",
            "allOf",
            "anyOf",
            "oneOf",
            "if",
            "then",
            "else",
            "not",
            "additionalItems",
            "additionalProperties",
            "unevaluatedItems",
            "unevaluatedProperties",
            "propertyNames",
            "contains",
            "contentSchema",
        ] {
            if let Some(v) = m.get(key) {
                if let Some(a) = v.as_array() {
                    for child in a {
                        walk(child, root, trail, budget)?
                    }
                } else {
                    walk(v, root, trail, budget)?
                }
            }
        }
    }
    trail.remove(&address);
    Ok(())
}
fn compile(s: &Value) -> Result<Validator, String> {
    count(s, 0, &mut 3500)?;
    walk(s, s, &mut HashSet::new(), &mut 1600)?;
    jsonschema::options()
        .with_pattern_options(
            PatternOptions::regex()
                .size_limit(512 * 1024)
                .dfa_size_limit(512 * 1024),
        )
        .build(s)
        .map_err(|e| {
            format!(
                "Invalid or unsupported schema at {} ({})",
                e.instance_path, e.schema_path
            )
        })
}
pub fn validate(instance: &Value, schema: &Value) -> Result<Vec<String>, String> {
    count(instance, 0, &mut 10000)?;
    let v = compile(schema)?;
    Ok(v.iter_errors(instance)
        .take(30)
        .map(|e| {
            format!(
                "{}: failed schema constraint {}",
                if e.instance_path.as_str().is_empty() {
                    "/"
                } else {
                    e.instance_path.as_str()
                },
                e.schema_path
            )
            .chars()
            .take(450)
            .collect()
        })
        .collect())
}
pub fn infer(v: &Value) -> Value {
    fn shape(v: &Value, depth: u8, budget: &mut usize) -> Value {
        if depth > 28 || *budget == 0 {
            return json!(true);
        }
        *budget -= 1;
        match v {
            Value::Object(m) => {
                let props: Map<_, _> = m
                    .iter()
                    .map(|(k, x)| (k.clone(), shape(x, depth + 1, budget)))
                    .collect();
                json!({"type":"object","properties":props,"required":m.keys().collect::<Vec<_>>()})
            }
            Value::Array(a) => {
                let mut variants = vec![];
                for x in a {
                    let n = shape(x, depth + 1, budget);
                    if n == Value::Bool(true) || variants.len() >= 32 {
                        return json!({"type":"array"});
                    }
                    if !variants.contains(&n) {
                        variants.push(n)
                    }
                }
                match variants.len() {
                    0 => json!({"type":"array"}),
                    1 => json!({"type":"array","items":variants[0]}),
                    _ => json!({"type":"array","items":{"anyOf":variants}}),
                }
            }
            _ => {
                json!({"type":match v{Value::Null=>"null",Value::Bool(_)=>"boolean",Value::String(_)=>"string",Value::Number(n) if n.is_i64()||n.is_u64()=>"integer",_=>"number"}})
            }
        }
    }
    let mut s = shape(v, 0, &mut 2200);
    if let Some(m) = s.as_object_mut() {
        m.insert(
            "$schema".into(),
            json!("https://json-schema.org/draft/2020-12/schema"),
        );
    }
    s
}
struct Rng(u64);
impl Rng {
    fn u(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 32) as usize) % n.max(1)
    }
}
fn candidate(
    s: &Value,
    root: &Value,
    r: &mut Rng,
    depth: usize,
    remaining: &mut usize,
) -> Option<Value> {
    if depth > 24 || *remaining == 0 {
        return None;
    }
    *remaining -= 1;
    if let Some(b) = s.as_bool() {
        return b.then(|| json!(r.u(100)));
    }
    if let Some(p) = s.get("$ref").and_then(Value::as_str) {
        return candidate(
            root.pointer(p.strip_prefix('#')?)?,
            root,
            r,
            depth + 1,
            remaining,
        );
    }
    if let Some(x) = s.get("const") {
        return Some(x.clone());
    }
    for k in ["enum", "examples"] {
        if let Some(a) = s.get(k).and_then(Value::as_array) {
            if !a.is_empty() {
                return Some(a[r.u(a.len())].clone());
            }
        }
    }
    if let Some(d) = s.get("default") {
        if r.u(3) == 0 {
            return Some(d.clone());
        }
    }
    for k in ["anyOf", "oneOf", "allOf"] {
        if let Some(a) = s.get(k).and_then(Value::as_array) {
            if a.is_empty() {
                return None;
            }
            if k != "allOf" {
                return candidate(&a[r.u(a.len())], root, r, depth + 1, remaining);
            }
            let mut combined = Map::new();
            let mut other = None;
            for sub in a {
                match candidate(sub, root, r, depth + 1, remaining)? {
                    Value::Object(o) => combined.extend(o),
                    x => other = Some(x),
                }
            }
            return Some(if combined.is_empty() {
                other.unwrap_or(Value::Object(combined))
            } else {
                Value::Object(combined)
            });
        }
    }
    let ty = s.get("type");
    let kind = ty
        .and_then(Value::as_str)
        .or_else(|| {
            let a = ty?.as_array()?;
            a.get(r.u(a.len()))?.as_str()
        })
        .unwrap_or_else(|| {
            if s.get("properties").is_some() || s.get("required").is_some() {
                "object"
            } else if s.get("items").is_some() {
                "array"
            } else if s.get("pattern").is_some() {
                "string"
            } else {
                ["string", "integer", "boolean", "null"][r.u(4)]
            }
        });
    Some(match kind {
        "object" => {
            let mut m = Map::new();
            let req = s.get("required").and_then(Value::as_array);
            if let Some(props) = s.get("properties").and_then(Value::as_object) {
                for (k, v) in props {
                    let required = req.is_some_and(|a| a.iter().any(|x| x.as_str() == Some(k)));
                    if required || r.u(2) == 0 {
                        m.insert(k.clone(), candidate(v, root, r, depth + 1, remaining)?);
                    }
                }
            }
            if let Some(req) = req {
                for key in req {
                    if let Some(key) = key.as_str() {
                        if !m.contains_key(key) {
                            let v = candidate(
                                s.get("additionalProperties").unwrap_or(&Value::Bool(true)),
                                root,
                                r,
                                depth + 1,
                                remaining,
                            )?;
                            m.insert(key.to_owned(), v);
                        }
                    }
                }
            }
            Value::Object(m)
        }
        "array" => {
            let lo = s.get("minItems").and_then(Value::as_u64).unwrap_or(0);
            let hi = s
                .get("maxItems")
                .and_then(Value::as_u64)
                .unwrap_or(lo.saturating_add(3))
                .min(128);
            if lo > hi {
                return None;
            }
            let n = lo as usize + r.u((hi - lo + 1) as usize);
            let mut a = vec![];
            for i in 0..n {
                let sub = s
                    .get("prefixItems")
                    .and_then(|x| x.get(i))
                    .or_else(|| {
                        s.get("items")
                            .and_then(|x| if x.is_array() { x.get(i) } else { Some(x) })
                    })
                    .unwrap_or(&Value::Bool(true));
                a.push(candidate(sub, root, r, depth + 1, remaining)?)
            }
            Value::Array(a)
        }
        "integer" | "number" => {
            let step = s
                .get("multipleOf")
                .and_then(Value::as_f64)
                .filter(|x| *x > 0.0)
                .unwrap_or(if kind == "integer" { 1.0 } else { 0.5 });
            let min = s.get("minimum").and_then(Value::as_f64).or_else(|| {
                s.get("exclusiveMinimum")
                    .and_then(Value::as_f64)
                    .map(|n| n + step)
            });
            let max = s.get("maximum").and_then(Value::as_f64).or_else(|| {
                s.get("exclusiveMaximum")
                    .and_then(Value::as_f64)
                    .map(|n| n - step)
            });
            let lo = (min.unwrap_or_else(|| max.unwrap_or(100.).min(100.) - 100.) / step).ceil();
            let hi = (max.unwrap_or(lo * step + 100.) / step).floor();
            if lo > hi {
                return None;
            }
            let n = (lo + r.u((hi - lo + 1.).clamp(1., 100000.) as usize) as f64) * step;
            if kind == "integer" {
                json!(n as i64)
            } else {
                json!(n)
            }
        }
        "boolean" => json!(r.u(2) == 0),
        "null" => Value::Null,
        "string" => {
            let min = s.get("minLength").and_then(Value::as_u64).unwrap_or(0);
            let max = s
                .get("maxLength")
                .and_then(Value::as_u64)
                .unwrap_or(min.saturating_add(8))
                .min(1024);
            if min > max {
                return None;
            }
            let length = (min as usize) + r.u((max - min + 1) as usize);
            let chars = match r.u(4) {
                0 => b"0123456789".as_slice(),
                1 => b"ABCDEFGHIJKLMNOPQRSTUVWXYZ",
                _ => b"abcdefghijklmnopqrstuvwxyz",
            };
            json!((0..length)
                .map(|_| chars[r.u(chars.len())] as char)
                .collect::<String>())
        }
        _ => return None,
    })
}
pub fn sample(schema: &Value) -> Result<Value, String> {
    let validator = compile(schema)?;
    let mut rand = Rng(SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos() as u64);
    for _ in 0..64 {
        if let Some(v) = candidate(schema, schema, &mut rand, 0, &mut 384) {
            if validator.is_valid(&v) {
                return Ok(v);
            }
        }
    }
    Err("No valid sample found within the generator limits; supply examples for complex patterns or constraints.".into())
}
/// Case-sensitive basename globs: '*' and '?', never path traversal.
pub fn filename_matches(glob: &str, basename: &str) -> Result<bool, String> {
    if glob.is_empty()
        || glob.len() > 180
        || basename.len() > 512
        || glob.contains(['/', '\\'])
        || basename.contains(['/', '\\'])
        || glob.chars().any(char::is_control)
    {
        return Err(
            "Use a filename glob without path separators (for example *.config.json)".into(),
        );
    }
    let mut pat = String::from("^");
    for c in glob.chars() {
        match c {
            '*' => pat.push_str(".*"),
            '?' => pat.push('.'),
            c => pat.push_str(&regex::escape(&c.to_string())),
        }
    }
    pat.push('$');
    regex::RegexBuilder::new(&pat)
        .size_limit(128 * 1024)
        .build()
        .map(|r| r.is_match(basename))
        .map_err(|_| "Invalid filename pattern".into())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn constraints_and_local_refs() {
        let s = json!({"$defs":{"n":{"type":"integer","minimum":11}},"type":"object","required":["x"],"properties":{"x":{"$ref":"#/$defs/n"}}});
        assert!(validate(&json!({"x":12}), &s).unwrap().is_empty());
        assert!(validate(&json!({"x":9}), &s).unwrap()[0].contains("/x"));
        assert!(validate(&json!(1), &json!({"$ref":"https://example.com/schema"})).is_err());
        assert!(validate(&json!({}), &json!({"$defs":{"x":{"$ref":"#/$defs/x"}}})).is_err());
    }
    #[test]
    fn infer_and_generate() {
        let doc = json!({"文字":[1,"a",42],"b":true});
        let s = infer(&doc);
        assert!(validate(&doc, &s).unwrap().is_empty());
        for _ in 0..4 {
            let v = sample(&s).unwrap();
            assert!(validate(&v, &s).unwrap().is_empty())
        }
        assert!(sample(&Value::Bool(false)).is_err());
        assert!(
            sample(&json!({"minimum":200,"maximum":300,"type":"integer","multipleOf":3})).is_ok()
        );
    }
    #[test]
    fn glob_case() {
        assert!(filename_matches("*.config.json", "阿.config.json").unwrap());
        assert!(!filename_matches("*.json", "a.json.old").unwrap());
        assert!(filename_matches("../a", "a").is_err());
    }
}
