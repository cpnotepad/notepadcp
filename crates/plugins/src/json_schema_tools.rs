// SPDX-License-Identifier: MIT
//! Offline schema utilities. A schema is data, never a file, script or remote URL.
use jsonschema::{PatternOptions, Validator};
use serde_json::{json, Map, Value};
use std::{
    collections::HashSet,
    time::{SystemTime, UNIX_EPOCH},
};

const MAX_SCHEMA_NODES: usize = 3500;
const MAX_INSTANCE_NODES: usize = 10000;
const MAX_VALUE_BYTES: usize = 256 * 1024;
const MAX_WORK: usize = 2_000_000;

fn count(v: &Value, node_limit: usize) -> Result<usize, String> {
    fn visit(
        v: &Value,
        depth: usize,
        nodes: &mut usize,
        bytes: &mut usize,
        node_limit: usize,
    ) -> Result<(), String> {
        *nodes += 1;
        if depth > 48 || *nodes > node_limit {
            return Err("JSON is too large or too deeply nested for schema tools".into());
        }
        // Include string values and property names, even if not evaluated as schemas.
        match v {
            Value::String(s) => *bytes = bytes.saturating_add(s.len()),
            Value::Array(a) => {
                if a.len() > 1024 {
                    return Err("JSON arrays are limited to 1024 elements by schema tools".into());
                }
                for x in a {
                    visit(x, depth + 1, nodes, bytes, node_limit)?;
                }
            }
            Value::Object(m) => {
                if m.len() > 1024 {
                    return Err(
                        "JSON objects are limited to 1024 properties by schema tools".into(),
                    );
                }
                for (k, x) in m {
                    *bytes = bytes.saturating_add(k.len());
                    visit(x, depth + 1, nodes, bytes, node_limit)?;
                }
            }
            _ => {}
        }
        if *bytes > MAX_VALUE_BYTES {
            return Err("JSON string data exceeds 256 KiB".into());
        }
        Ok(())
    }
    let (mut nodes, mut bytes) = (0, 0);
    visit(v, 0, &mut nodes, &mut bytes, node_limit)?;
    Ok(nodes)
}
// Enumerate actual schema positions; examples, consts, enum and annotations are data.
fn children(s: &Value) -> Vec<&Value> {
    let Some(m) = s.as_object() else {
        return vec![];
    };
    let mut out = vec![];
    for key in [
        "properties",
        "patternProperties",
        "$defs",
        "definitions",
        "dependentSchemas",
        "dependencies",
    ] {
        if let Some(map) = m.get(key).and_then(Value::as_object) {
            out.extend(
                map.values()
                    .filter(|v| key != "dependencies" || !v.is_array()),
            );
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
                out.extend(a);
            } else {
                out.push(v);
            }
        }
    }
    out
}
fn address(v: &Value) -> usize {
    v as *const _ as usize
}

fn reference_target<'a>(root: &'a Value, fragment: &str) -> Option<&'a Value> {
    // URI fragments encode UTF-8 bytes first, then apply JSON Pointer escaping.
    let b = fragment.strip_prefix('#')?.as_bytes();
    let mut decoded = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let h = |b: u8| (b as char).to_digit(16).map(|n| n as u8);
            decoded.push(h(*b.get(i + 1)?)? * 16 + h(*b.get(i + 2)?)?);
            i += 3;
        } else {
            decoded.push(b[i]);
            i += 1;
        }
    }
    let pointer = String::from_utf8(decoded).ok()?;
    if !pointer.starts_with('/') {
        return None;
    }
    let mut chars = pointer.chars();
    while let Some(c) = chars.next() {
        if c == '~' && !matches!(chars.next(), Some('0' | '1')) {
            return None;
        }
    }
    root.pointer(&pointer)
}

fn collect_schema_positions(s: &Value, addresses: &mut HashSet<usize>) -> Result<(), String> {
    if !s.is_boolean() && !s.is_object() {
        return Err("Expected a schema object or boolean".into());
    }
    addresses.insert(address(s));
    for sub in children(s) {
        collect_schema_positions(sub, addresses)?;
    }
    Ok(())
}
fn walk(
    s: &Value,
    root: &Value,
    positions: &HashSet<usize>,
    trail: &mut HashSet<usize>,
    budget: &mut usize,
) -> Result<(), String> {
    if *budget == 0 || trail.len() > 32 {
        return Err("Schema reference/branch complexity limit exceeded".into());
    }
    *budget -= 1;
    let here = address(s);
    if !trail.insert(here) {
        return Err("Recursive schema references are not supported in this editor".into());
    }
    if let Some(m) = s.as_object() {
        // A nested resource changes pointer scope and can change dialect. This
        // offline subset intentionally keeps a single local resource and draft.
        if here != address(root) && ["$id", "id", "$schema"].iter().any(|k| m.contains_key(*k)) {
            return Err("Nested schema resources or dialect changes are unsupported".into());
        }
        for key in ["$ref", "$dynamicRef", "$recursiveRef"] {
            if let Some(v) = m.get(key) {
                let r = v.as_str().ok_or("Invalid schema reference")?;
                if key != "$ref" || r.len() > 4096 {
                    return Err("Only bounded, local, nonrecursive JSON Pointer schema references are supported".into());
                }
                let target = reference_target(root, r)
                    .filter(|v| positions.contains(&address(v)))
                    .ok_or("Local schema reference must point to an actual schema position")?;
                walk(target, root, positions, trail, budget)?;
            }
        }
        if let Some(u) = m.get("$schema") {
            if !u.as_str().is_some_and(|u| {
                matches!(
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
        }
        if m.get("pattern")
            .and_then(Value::as_str)
            .is_some_and(|p| p.len() > 256)
            || m.get("patternProperties")
                .and_then(Value::as_object)
                .is_some_and(|o| o.keys().any(|k| k.len() > 256))
        {
            return Err("Schema pattern is too long".into());
        }
        for sub in children(s) {
            walk(sub, root, positions, trail, budget)?;
        }
    }
    trail.remove(&here);
    Ok(())
}
struct OfflineOnly;
impl jsonschema::Retrieve for OfflineOnly {
    fn retrieve(
        &self,
        _: &jsonschema::Uri<String>,
    ) -> Result<Value, Box<dyn std::error::Error + Send + Sync>> {
        Err("External schema retrieval is disabled".into())
    }
}
fn compile(s: &Value) -> Result<(Validator, usize), String> {
    count(s, MAX_SCHEMA_NODES)?;
    let mut positions = HashSet::new();
    collect_schema_positions(s, &mut positions)?;
    let mut budget = 1600;
    walk(s, s, &positions, &mut HashSet::new(), &mut budget)?;
    let v = jsonschema::options()
        .with_retriever(OfflineOnly)
        .with_pattern_options(
            PatternOptions::regex()
                .size_limit(256 * 1024)
                .dfa_size_limit(256 * 1024),
        )
        .build(s)
        .map_err(|e| {
            format!(
                "Invalid or unsupported schema at {} ({})",
                e.instance_path, e.schema_path
            )
        })?;
    Ok((v, 1600 - budget))
}
fn bound_work(nodes: usize, schema_work: usize) -> Result<(), String> {
    if nodes.saturating_mul(schema_work) > MAX_WORK {
        Err("Combined schema and instance complexity limit exceeded".into())
    } else {
        Ok(())
    }
}
pub fn validate(instance: &Value, schema: &Value) -> Result<Vec<String>, String> {
    let nodes = count(instance, MAX_INSTANCE_NODES)?;
    let (v, work) = compile(schema)?;
    bound_work(nodes, work)?;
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
                // Do not enumerate or duplicate all keys after the shared budget expires.
                if m.len() > *budget
                    || m.len() > 512
                    || m.keys()
                        .try_fold(0usize, |sum, k| sum.checked_add(k.len()))
                        .is_none_or(|sum| sum > 64 * 1024)
                {
                    return json!({"type":"object"});
                }
                let props: Map<_, _> = m
                    .iter()
                    .map(|(k, x)| (k.clone(), shape(x, depth + 1, budget)))
                    .collect();
                if *budget == 0 {
                    json!({"type":"object"})
                } else {
                    json!({"type":"object","properties":props,"required":m.keys().collect::<Vec<_>>()})
                }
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
fn clone_candidate(v: &Value, remaining: &mut usize) -> Option<Value> {
    let n = count(v, *remaining).ok()?;
    *remaining -= n;
    Some(v.clone())
}
// Generation uses a conservative approximation to intersections. The actual
// validator remains authoritative and rejects every candidate not satisfying all clauses.
fn merge_constraints(out: &mut Map<String, Value>, sub: &Value) -> Option<()> {
    if sub == &Value::Bool(true) {
        return Some(());
    }
    for (k, v) in sub.as_object()? {
        match k.as_str() {
            "required" => {
                let mut a = out
                    .get(k)
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                for x in v.as_array()? {
                    if !a.contains(x) {
                        a.push(x.clone());
                    }
                }
                out.insert(k.clone(), Value::Array(a));
            }
            "properties" => {
                let mut p = out
                    .get(k)
                    .and_then(Value::as_object)
                    .cloned()
                    .unwrap_or_default();
                for (name, schema) in v.as_object()? {
                    if let Some(old) = p.remove(name) {
                        p.insert(name.clone(), json!({"allOf":[old,schema]}));
                    } else {
                        p.insert(name.clone(), schema.clone());
                    }
                }
                out.insert(k.clone(), Value::Object(p));
            }
            "minimum" | "exclusiveMinimum" | "minItems" | "minLength" | "minProperties"
            | "maximum" | "exclusiveMaximum" | "maxItems" | "maxLength" | "maxProperties" => {
                let use_new = out
                    .get(k)
                    .and_then(Value::as_f64)
                    .zip(v.as_f64())
                    .is_none_or(|(old, new)| {
                        if k.starts_with("min") || k == "exclusiveMinimum" {
                            new > old
                        } else {
                            new < old
                        }
                    });
                if use_new {
                    out.insert(k.clone(), v.clone());
                }
            }
            _ => {
                out.insert(k.clone(), v.clone());
            }
        }
    }
    Some(())
}
// Small useful regex subset for sample generation (not validation): literals,
// ASCII ranges/classes, digit/word/space escapes and simple repeat counts.
fn pattern_sample(pattern: &str, r: &mut Rng, min: usize, max: usize) -> Option<String> {
    let mut chars = pattern
        .trim_start_matches('^')
        .trim_end_matches('$')
        .chars()
        .peekable();
    let mut atoms: Vec<(Vec<char>, usize, usize)> = vec![];
    while let Some(c) = chars.next() {
        let set = match c {
            '[' => {
                let mut a = vec![];
                if chars.peek() == Some(&'^') {
                    return None;
                }
                loop {
                    let ch = chars.next()?;
                    if ch == ']' {
                        break;
                    }
                    if ch == '\\' {
                        return None;
                    }
                    if chars.peek() == Some(&'-') {
                        chars.next();
                        let end = chars.next()?;
                        if !ch.is_ascii() || !end.is_ascii() || ch > end {
                            return None;
                        }
                        a.extend((ch as u8..=end as u8).map(char::from));
                    } else {
                        a.push(ch)
                    }
                }
                a
            }
            '\\' => match chars.next()? {
                'd' => ('0'..='9').collect(),
                'w' => ('a'..='z').chain('0'..='9').chain(['_']).collect(),
                's' => vec![' '],
                x if r".^$*+?{}[]()|\".contains(x) => vec![x],
                _ => return None,
            },
            '.' => ('a'..='z').collect(),
            '(' | ')' | '|' | '*' | '+' | '?' | '{' | '}' | '^' | '$' => return None,
            x => vec![x],
        };
        if set.is_empty() {
            return None;
        }
        let (lo, hi) = match chars.peek() {
            Some('?') => {
                chars.next();
                (0, 1)
            }
            Some('*') => {
                chars.next();
                (0, max)
            }
            Some('+') => {
                chars.next();
                (1, max)
            }
            Some('{') => {
                chars.next();
                let mut lo = String::new();
                let mut hi = String::new();
                while chars.peek().is_some_and(|c| c.is_ascii_digit()) {
                    lo.push(chars.next()?);
                }
                let lo: usize = lo.parse().ok()?;
                let hi = if chars.peek() == Some(&',') {
                    chars.next();
                    while chars.peek().is_some_and(|c| c.is_ascii_digit()) {
                        hi.push(chars.next()?);
                    }
                    if hi.is_empty() {
                        max
                    } else {
                        hi.parse().ok()?
                    }
                } else {
                    lo
                };
                if chars.next() != Some('}') {
                    return None;
                }
                (lo, hi)
            }
            _ => (1, 1),
        };
        if lo > hi || lo > max {
            return None;
        }
        atoms.push((set, lo, hi.min(max)));
    }
    let base: usize = atoms.iter().map(|(_, lo, _)| *lo).sum();
    let ceiling: usize = atoms.iter().map(|(_, _, hi)| *hi).sum::<usize>().min(max);
    if base > max || ceiling < min || base > ceiling {
        return None;
    }
    let floor = base.max(min);
    let mut extra = floor + r.u(ceiling - floor + 1) - base;
    let mut out = String::new();
    for (set, lo, hi) in atoms {
        let use_extra = extra.min(hi - lo);
        extra -= use_extra;
        for _ in 0..lo + use_extra {
            out.push(set[r.u(set.len())]);
        }
    }
    Some(out)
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
        return candidate(reference_target(root, p)?, root, r, depth + 1, remaining);
    }
    if let Some(x) = s.get("const") {
        return clone_candidate(x, remaining);
    }
    for k in ["enum", "examples"] {
        if let Some(a) = s.get(k).and_then(Value::as_array) {
            if !a.is_empty() {
                let value = &a[r.u(a.len())];
                if k == "enum" || r.u(3) == 0 {
                    return clone_candidate(value, remaining);
                }
            }
        }
    }
    if let Some(d) = s.get("default") {
        if r.u(3) == 0 {
            return clone_candidate(d, remaining);
        }
    }
    for k in ["anyOf", "oneOf", "allOf"] {
        if let Some(a) = s.get(k).and_then(Value::as_array) {
            if a.is_empty() {
                return None;
            }
            let mut merged = s.as_object()?.clone();
            merged.remove(k);
            if k == "allOf" {
                for sub in a {
                    merge_constraints(&mut merged, sub)?;
                }
            } else {
                merge_constraints(&mut merged, &a[r.u(a.len())])?;
            }
            let combined = Value::Object(merged);
            // Bound intermediate copies, not just candidate output.
            let cost = count(&combined, remaining.saturating_mul(2)).ok()?;
            *remaining = remaining.saturating_sub(cost / 2);
            return candidate(&combined, root, r, depth + 1, remaining);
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
            let required: HashSet<&str> = s
                .get("required")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            let lo = s
                .get("minProperties")
                .and_then(Value::as_u64)
                .unwrap_or(0)
                .min(129);
            let hi = s
                .get("maxProperties")
                .and_then(Value::as_u64)
                .unwrap_or(128)
                .min(128);
            if lo > hi || required.len() > hi as usize {
                return None;
            }
            let mut m = Map::new();
            let props = s.get("properties").and_then(Value::as_object);
            let additional = s.get("additionalProperties").unwrap_or(&Value::Bool(true));
            for key in &required {
                let sub = props.and_then(|p| p.get(*key)).unwrap_or(additional);
                m.insert(
                    (*key).to_owned(),
                    candidate(sub, root, r, depth + 1, remaining)?,
                );
            }
            if let Some(props) = props {
                for (k, v) in props {
                    if m.len() >= hi as usize {
                        break;
                    }
                    if required.contains(k.as_str()) {
                        continue;
                    }
                    if m.len() < lo as usize || r.u(2) == 0 {
                        if let Some(value) = candidate(v, root, r, depth + 1, remaining) {
                            m.insert(k.clone(), value);
                        }
                    }
                }
            }
            let mut i = 0;
            while m.len() < lo as usize {
                let key = format!("property{i}");
                i += 1;
                if !m.contains_key(&key) {
                    m.insert(key, candidate(additional, root, r, depth + 1, remaining)?);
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
                        s.get("items").and_then(|x| {
                            if x.is_array() {
                                x.get(i).or_else(|| s.get("additionalItems"))
                            } else {
                                Some(x)
                            }
                        })
                    })
                    .unwrap_or(&Value::Bool(true));
                let unique = s.get("uniqueItems") == Some(&Value::Bool(true));
                let mut accepted = None;
                for _ in 0..if unique { 8 } else { 1 } {
                    let value = candidate(sub, root, r, depth + 1, remaining)?;
                    if !unique || !a.contains(&value) {
                        accepted = Some(value);
                        break;
                    }
                }
                a.push(accepted?)
            }
            Value::Array(a)
        }
        "integer" | "number" => {
            let mut step = s
                .get("multipleOf")
                .and_then(Value::as_f64)
                .filter(|x| *x > 0.0)
                .unwrap_or(if kind == "integer" { 1.0 } else { 0.5 });
            if !step.is_finite() {
                return None;
            }
            if kind == "integer" && step.fract() != 0.0 {
                // Find a small positive integral multiple, without truncating to
                // a value that violates the multipleOf constraint.
                step = (1..=1000)
                    .map(|i| step * i as f64)
                    .find(|v| (*v - v.round()).abs() < 1e-9)?
                    .round();
                if step == 0.0 {
                    return None;
                }
            }
            let lower = s.get("minimum").and_then(Value::as_f64);
            let upper = s.get("maximum").and_then(Value::as_f64);
            let exclusive_lo = s
                .get("exclusiveMinimum")
                .and_then(Value::as_f64)
                .or_else(|| {
                    (s.get("exclusiveMinimum") == Some(&Value::Bool(true)))
                        .then_some(lower)
                        .flatten()
                });
            let exclusive_hi = s
                .get("exclusiveMaximum")
                .and_then(Value::as_f64)
                .or_else(|| {
                    (s.get("exclusiveMaximum") == Some(&Value::Bool(true)))
                        .then_some(upper)
                        .flatten()
                });
            let mut lo = lower.map(|v| (v / step).ceil()).unwrap_or(-100.0);
            let mut hi = upper.map(|v| (v / step).floor()).unwrap_or(100.0);
            if let Some(v) = exclusive_lo {
                lo = if lower.is_none() {
                    (v / step).floor() + 1.0
                } else {
                    lo.max((v / step).floor() + 1.0)
                }
            }
            if let Some(v) = exclusive_hi {
                hi = if upper.is_none() {
                    (v / step).ceil() - 1.0
                } else {
                    hi.min((v / step).ceil() - 1.0)
                }
            }
            if lower.is_none() && exclusive_lo.is_none() {
                lo = hi.min(100.0) - 100.0;
            }
            if upper.is_none() && exclusive_hi.is_none() {
                hi = lo.max(-100.0) + 100.0;
            }
            if !lo.is_finite() || !hi.is_finite() || lo > hi {
                return None;
            }
            let n = (lo + r.u((hi - lo + 1.0).clamp(1.0, 100000.0) as usize) as f64) * step;
            if !n.is_finite() {
                return None;
            }
            if kind == "integer" {
                if n.fract() != 0.0 || n < i64::MIN as f64 || n >= i64::MAX as f64 {
                    return None;
                }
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
            if let Some(pattern) = s.get("pattern").and_then(Value::as_str) {
                if let Some(value) = pattern_sample(pattern, r, min as usize, max as usize) {
                    return Some(Value::String(value));
                }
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
    let (validator, work) = compile(schema)?;
    let mut rand = Rng(SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos() as u64);
    // Shared generation and validation work cap in addition to bounds per draft.
    let mut total_budget = 8192usize;
    let mut validation_budget = MAX_WORK;
    for _ in 0..48 {
        let start = total_budget.min(384);
        let mut remaining = start;
        let value = candidate(schema, schema, &mut rand, 0, &mut remaining);
        total_budget = total_budget.saturating_sub((start - remaining).max(1));
        if let Some(v) = value {
            if let Ok(nodes) = count(&v, 384) {
                let cost = nodes.saturating_mul(work);
                if cost > validation_budget {
                    break;
                }
                validation_budget -= cost;
                if validator.is_valid(&v) {
                    return Ok(v);
                }
            }
        }
        if total_budget == 0 {
            break;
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
        || basename.chars().any(char::is_control)
    {
        return Err(
            "Use a filename glob without path separators (for example *.config.json)".into(),
        );
    }
    let mut pat = String::from(r"\A");
    for c in glob.chars() {
        match c {
            '*' => pat.push_str(".*"),
            '?' => pat.push('.'),
            c => pat.push_str(&regex::escape(&c.to_string())),
        }
    }
    pat.push_str(r"\z");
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
    #[test]
    fn pointer_scope_and_escaped_unicode() {
        let s = json!({"$defs":{"a/b~ c":{"type":"integer"}},"$ref":"#/$defs/a~1b~0%20c"});
        assert!(validate(&json!(7), &s).unwrap().is_empty());
        assert!(!validate(&json!("7"), &s).unwrap().is_empty());
        assert!(validate(
            &json!({}),
            &json!({"const":{"type":"object"},"$ref":"#/const"})
        )
        .is_err());
        assert!(validate(
            &json!(1),
            &json!({"$defs":{"a":{"$id":"other","type":"integer"}},"$ref":"#/$defs/a"})
        )
        .is_err());
        assert!(validate(
            &json!({"$ref":"not a schema ref"}),
            &json!({"const":{"$ref":"not a schema ref"}})
        )
        .unwrap()
        .is_empty());
    }
    #[test]
    fn generation_constraints_and_bounds() {
        for schema in [
            json!({"type":"integer","multipleOf":0.5,"exclusiveMinimum":3,"maximum":4}),
            json!({"allOf":[{"type":"integer","minimum":200},{"maximum":200}]}),
            json!({"type":"string","pattern":"^[A-Z]{2}[0-9]{3}$"}),
            json!({"type":"string","pattern":r"^\d{4}$","minLength":4}),
            json!({"type":"object","minProperties":3,"maxProperties":3,"properties":{"x":{"type":"integer"}},"required":["x"]}),
            json!({"type":"array","items":{"enum":[1,2,3]},"minItems":3,"maxItems":3,"uniqueItems":true}),
        ] {
            let generated = sample(&schema).unwrap_or_else(|e| panic!("{schema}: {e}"));
            assert!(
                validate(&generated, &schema).unwrap().is_empty(),
                "{schema}: {generated}"
            );
        }
        let wide = Value::Array(vec![json!(1); 1025]);
        assert!(validate(&wide, &json!(true)).is_err());
        let large = json!("a".repeat(MAX_VALUE_BYTES + 1));
        assert!(validate(&large, &json!(true)).is_err());
        assert!(infer(&Value::Object(
            (0..10000).map(|n| (n.to_string(), json!(1))).collect()
        ))
        .get("properties")
        .is_none());
    }
}
