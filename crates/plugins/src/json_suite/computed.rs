// SPDX-License-Identifier: MIT
//! Read-only aggregates. Results have no location in the source document.
#[path = "computed_groups.rs"]
mod groups;
use super::{
    query::{singular_query, Decimal},
    query_nodes, Node, Result, MAX_INPUT, MAX_NODES,
};
use num_bigint::BigInt;
use std::{cmp::Ordering, collections::BTreeMap};

fn append(dst: &mut String, s: &str) -> Result<()> {
    if s.len() > MAX_INPUT.saturating_sub(dst.len()) {
        return Err("Computed result exceeds 1 MiB".into());
    }
    dst.push_str(s);
    Ok(())
}
fn property(node: &Node) -> Result<String> {
    let key = node
        .path
        .rsplit_once('/')
        .ok_or("Object item has no key")?
        .1;
    // RFC 6901 decoding order matters for the string "~01".
    serde_json::to_string(&key.replace("~1", "/").replace("~0", "~")).map_err(|e| e.to_string())
}
fn literal<'s>(s: &'s str, n: &Node) -> Result<&'s str> {
    s.get(n.range.clone()).ok_or("Invalid source range".into())
}

/// Exact finite decimal sum. Bound scales and digits before BigInt operations.
/// The source is never changed, even when the range cannot be represented.
fn sum(raw: impl Iterator<Item = Result<String>>) -> Result<String> {
    let mut bins: BTreeMap<i64, BigInt> = BTreeMap::new();
    for token in raw {
        let token = token?;
        let decimal = Decimal::parse(match token.as_str() {
            "true" => "1",
            "false" => "0",
            s => s,
        })?;
        let (neg, digits, scale) = decimal.fixed_parts()?;
        if digits.is_empty() {
            continue;
        }
        if digits.len() > 1024 || !(-1024..=1024).contains(&scale) {
            return Err(
                "Exact sum supports up to 1024 significant digits and decimal scales of ±1024"
                    .into(),
            );
        }
        let n = BigInt::parse_bytes(digits, 10).ok_or("Invalid numeric coefficient")?;
        *bins.entry(scale).or_default() += if neg { -n } else { n };
    }
    let Some(min) = bins.keys().next().copied() else {
        return Ok("0".into());
    };
    let mut total = BigInt::default();
    let ten = BigInt::from(10);
    for (scale, n) in bins {
        total += n * ten.pow((scale - min) as u32);
    }
    if total == BigInt::default() {
        return Ok("0".into());
    }
    let word = total.to_str_radix(10);
    let (sign, digits) = word
        .strip_prefix('-')
        .map_or(("", word.as_str()), |s| ("-", s));
    let text = if min >= 0 {
        format!("{sign}{digits}{}", "0".repeat(min as usize))
    } else {
        let cut = digits.len() as i64 + min;
        let mut decimal = if cut <= 0 {
            format!("{sign}0.{}{digits}", "0".repeat((-cut) as usize))
        } else {
            format!(
                "{sign}{}.{}",
                &digits[..cut as usize],
                &digits[cut as usize..]
            )
        };
        while decimal.ends_with('0') {
            decimal.pop();
        }
        if decimal.ends_with('.') {
            decimal.pop();
        }
        decimal
    };
    Ok(text)
}

/// Returns None for a source-node query. A computed query returns a separate
/// JSON string; it never returns offsets, authorizes editing, or executes code.
pub fn query_result_json(source: &str, nodes: &[Node], input: &str) -> Result<Option<String>> {
    let input = input.trim();
    if input.is_empty() || (input.starts_with('@') && query_nodes(source, nodes, input).is_ok()) {
        return Ok(None);
    }
    // A successful existing aggregate retains exact lexical output and all
    // prior semantics. Composed calls and literals use the bounded AST.
    super::expr::expression_result_json(source, nodes, input).map(Some)
}

pub(super) const AGGREGATE_WORK: usize = groups::MAX_WORK;

pub(super) fn legacy_result(
    source: &str,
    nodes: &[Node],
    input: &str,
    remaining: &mut usize,
) -> Result<Option<String>> {
    let expr = input.trim();
    if expr.starts_with('@') || expr.is_empty() {
        return Ok(None);
    }
    if expr.len() > 4096 || source.len() > MAX_INPUT || nodes.len() > MAX_NODES {
        return Err("Query/source budget exceeded".into());
    }
    let (op, tail) = expr
        .split_once('(')
        .ok_or("Expected a source path or supported read-only function")?;
    let op = op.trim();
    if groups::supports(op) {
        let args = tail
            .strip_suffix(')')
            .ok_or("Missing closing parenthesis")?
            .trim();
        return groups::run(source, nodes, op, args, remaining).map(Some);
    }
    if !matches!(
        op,
        "len" | "keys" | "items" | "min" | "max" | "sum" | "enumerate" | "flatten"
    ) {
        return Err("Unknown or unsupported read-only function".into());
    }
    let arg = tail
        .strip_suffix(')')
        .ok_or("Missing closing parenthesis")?
        .trim();
    singular_query(arg)?;
    let found = query_nodes(source, nodes, arg)?;
    let [index] = found.as_slice() else {
        return Err(
            "Function argument must identify exactly one container (missing or duplicate path)"
                .into(),
        );
    };
    let obj = match literal(source, &nodes[*index])?.as_bytes().first() {
        Some(b'{') => true,
        Some(b'[') => false,
        _ => return Err("This function requires an object or array".into()),
    };
    if matches!(op, "items" | "keys") && !obj {
        return Err("This function requires an object".into());
    }
    if matches!(op, "enumerate" | "flatten" | "min" | "max" | "sum") && obj {
        return Err("This function requires an array".into());
    }
    let mut children = vec![Vec::<usize>::new(); nodes.len()];
    for (i, n) in nodes.iter().enumerate() {
        if let Some(parent) = n.parent {
            if parent >= i {
                return Err("Invalid source tree".into());
            }
            children[parent].push(i);
        }
    }
    // Reject duplicate ancestor keys even when only one branch contains
    // the final value. A direct legacy call cannot bypass AST ambiguity checks.
    let mut at = *index;
    while let Some(parent) = nodes[at].parent {
        if literal(source, &nodes[parent])?.starts_with('{') {
            let candidate = &nodes[at].path;
            let mut count = 0;
            for &sibling in &children[parent] {
                let cost = candidate
                    .len()
                    .saturating_add(nodes[sibling].path.len())
                    .saturating_add(1);
                *remaining = remaining
                    .checked_sub(cost)
                    .ok_or("Computed aggregate work limit exceeded")?;
                if nodes[sibling].path == *candidate {
                    count += 1;
                }
            }
            if count != 1 {
                return Err("Ambiguous duplicate ancestor key".into());
            }
        }
        at = parent;
    }
    let kids = &children[*index];
    // Charge conservative input work for exact arithmetic, raw traversal and
    // materializing output in addition to the expression's shared tree budget.
    let cost = literal(source, &nodes[*index])?
        .len()
        .saturating_mul(if op == "sum" { 16 } else { 2 })
        .saturating_add(kids.len());
    *remaining = remaining
        .checked_sub(cost)
        .ok_or("Computed aggregate work limit exceeded")?;
    let mut result = String::from("[");
    let mut first = true;
    let mut emit = |s: &str| -> Result<()> {
        if !first {
            append(&mut result, ",")?;
        }
        first = false;
        append(&mut result, s)
    };
    let raw = |i: usize| literal(source, &nodes[i]);
    match op {
        "len" => return Ok(Some(kids.len().to_string())),
        "min" | "max" => {
            let mut best: Option<(Decimal, &str)> = None;
            for &i in kids {
                let s = raw(i)?;
                let number =
                    Decimal::parse(s).map_err(|_| "Min/max require finite numeric values")?;
                if best.as_ref().is_none_or(|(b, _)| {
                    number.cmp(b)
                        == if op == "min" {
                            Ordering::Less
                        } else {
                            Ordering::Greater
                        }
                }) {
                    best = Some((number, s));
                }
            }
            return best
                .map(|(_, s)| Some(s.to_owned()))
                .ok_or("Cannot find min/max of an empty array".into());
        }
        "sum" => return sum(kids.iter().map(|&i| raw(i).map(str::to_owned))).map(Some),
        "keys" => {
            for &i in kids {
                emit(&property(&nodes[i])?)?
            }
        }
        "items" => {
            for &i in kids {
                emit(&format!("[{},{}]", property(&nodes[i])?, raw(i)?))?
            }
        }
        "enumerate" => {
            for (k, &i) in kids.iter().enumerate() {
                emit(&format!("[{k},{}]", raw(i)?))?
            }
        }
        "flatten" => {
            for &i in kids {
                if raw(i)?.starts_with('[') {
                    for &child in &children[i] {
                        emit(raw(child)?)?
                    }
                } else {
                    emit(raw(i)?)?
                }
            }
        }
        _ => unreachable!(),
    }
    append(&mut result, "]")?;
    Ok(Some(result))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn run(s: &str, q: &str) -> Result<String> {
        query_result_json(s, &super::super::tree(s)?, q)?.ok_or("not computed".into())
    }
    #[test]
    fn read_only_computed_results_partial_remespath() {
        let doc = r#"{"a/b~":[1.2000,9007199254740993,-0.199999999999999999999],"obj":{"dup":1,"dup":2,"a/b~":0}}"#;
        assert_eq!(run(doc, "len(@.obj)").unwrap(), "3");
        assert_eq!(run(doc, "keys(@.obj)").unwrap(), r#"["dup","dup","a/b~"]"#);
        assert_eq!(
            run(doc, "items(@.obj)").unwrap(),
            r#"[["dup",1],["dup",2],["a/b~",0]]"#
        );
        assert_eq!(
            run(doc, "sum(@.`a/b~`)").unwrap(),
            "9007199254740994.000000000000000000001"
        );
        assert_eq!(
            run(doc, "min(@.`a/b~`)").unwrap(),
            "-0.199999999999999999999"
        );
        assert_eq!(run(doc, "max(@.`a/b~`)").unwrap(), "9007199254740993");
        assert_eq!(
            run("[1,[2,[3]],4,[]]", "flatten(@)").unwrap(),
            "[1,2,[3],4]"
        );
        assert_eq!(
            run(r#"["x",-0.00]"#, "enumerate(@)").unwrap(),
            r#"[[0,"x"],[1,-0.00]]"#
        );
        assert_eq!(run("[true,1e2,false,-2.0]", "sum(@)").unwrap(), "99");
        assert!(run(doc, "len(@.obj.dup)").is_err());
        assert!(run(doc, "len(@.obj.unknown)").is_err());
        for q in ["sum(@[:])", "sum(@.obj)", "exec(@)", "sum(@) = 0"] {
            assert!(run(doc, q).is_err(), "{q}");
        }
        assert!(run("[]", "max(@)").is_err());
        assert!(run("[1e-1025]", "sum(@)").is_err());
        assert_eq!(run("[]", "sum(@)").unwrap(), "0");
        assert_eq!(run("[1.5,-1.5]", "sum(@)").unwrap(), "0");
    }
}
