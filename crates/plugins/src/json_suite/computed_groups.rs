// SPDX-License-Identifier: MIT
//! Bounded read-only grouping and ordering inspired by the documented RemesPath
//! group_by / sort_by / min_by / max_by / sorted functions. No callable key
//! expression or executable script; output never exposes editable source offsets.
use super::{append, literal, query_nodes, singular_query, Decimal, Node, Result};
use std::{
    cmp::Ordering,
    collections::{BTreeMap, BTreeSet},
};

const MAX_GROUP_KEYS: usize = 4;
pub(super) const MAX_WORK: usize = 32 * 1024 * 1024;

pub(super) fn supports(op: &str) -> bool {
    matches!(op, "group_by" | "sort_by" | "min_by" | "max_by" | "sorted")
}

/// Only top-level commas separate arguments. Quoted/backtick keys can contain
/// commas, brackets, parentheses and escapes. Nested function calls, braces
/// and assignments outside quotes are not expressions in this implementation.
fn arguments(expr: &str) -> Result<Vec<&str>> {
    let mut args = Vec::new();
    let mut start = 0;
    let mut bracket = 0usize;
    let mut quote = None;
    let mut escaped = false;
    for (i, c) in expr.char_indices() {
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '"' | '\x60' => quote = Some(c),
            '[' => {
                bracket += 1;
                if bracket > 16 {
                    return Err("Argument nesting exceeds limit".into());
                }
            }
            ']' => {
                bracket = bracket
                    .checked_sub(1)
                    .ok_or("Unbalanced argument brackets")?;
            }
            '(' | ')' | '{' | '}' | '=' | ';' => {
                return Err(
                    "Only a source path and literal key/index/boolean arguments are allowed".into(),
                )
            }
            ',' if bracket == 0 => {
                let part = expr[start..i].trim();
                if part.is_empty() || args.len() == MAX_GROUP_KEYS {
                    return Err("Empty or excessive function arguments".into());
                }
                args.push(part);
                start = i + 1;
            }
            _ => {}
        }
    }
    if quote.is_some() || bracket != 0 {
        return Err("Unterminated quote or argument brackets".into());
    }
    let part = expr[start..].trim();
    if part.is_empty() {
        return Err("Empty function argument".into());
    }
    args.push(part);
    Ok(args)
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Selector {
    Field(String),
    Index(i64),
}

fn selector(s: &str) -> Result<Selector> {
    let s = s.trim();
    if s.starts_with('"') {
        return serde_json::from_str::<String>(s)
            .map(Selector::Field)
            .map_err(|_| "Invalid quoted field key".into());
    }
    if s.starts_with('`') {
        // Same escape conventions as source path quoted fields: common
        // controls, backtick/backslash, unknown escape retained literally.
        let mut out = String::new();
        let mut chars = s[1..].chars();
        while let Some(c) = chars.next() {
            match c {
                '`' if chars.next().is_none() => return Ok(Selector::Field(out)),
                '`' => return Err("Unexpected text after quoted field key".into()),
                '\\' => match chars.next().ok_or("Incomplete key escape")? {
                    '`' => out.push('`'),
                    '\\' => out.push('\\'),
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    other => {
                        out.push('\\');
                        out.push(other);
                    }
                },
                c => out.push(c),
            }
        }
        return Err("Unterminated backtick field key".into());
    }
    let digits = s
        .strip_prefix('-')
        .or_else(|| s.strip_prefix('+'))
        .unwrap_or(s);
    if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
        return s
            .parse::<i64>()
            .map(Selector::Index)
            .map_err(|_| "Array index out of range".into());
    }
    if s.as_bytes()
        .first()
        .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return Ok(Selector::Field(s.into()));
    }
    Err("Expected a quoted/bare object key or signed array index".into())
}
fn selectors(s: &str, grouping: bool) -> Result<Vec<Selector>> {
    let keys = if grouping && s.starts_with("j`") {
        // RemesPath's quoted JSON literal form. Only a literal selector list
        // is interpreted, not arbitrary values or expressions.
        let Selector::Field(json) = selector(&s[1..])? else {
            return Err("Expected grouping key JSON literal".into());
        };
        let list: Vec<serde_json::Value> = serde_json::from_str(&json)
            .map_err(|_| "Expected a JSON array of literal grouping selectors")?;
        list.into_iter()
            .map(|key| match key {
                serde_json::Value::String(s) => Ok(Selector::Field(s)),
                serde_json::Value::Number(n) => n
                    .as_i64()
                    .map(Selector::Index)
                    .ok_or("Expected an exact signed array index".into()),
                _ => Err("Grouping key literals must be strings or signed integer indices".into()),
            })
            .collect::<Result<Vec<_>>>()?
    } else if grouping && s.starts_with('[') {
        let body = s
            .strip_prefix('[')
            .and_then(|s| s.strip_suffix(']'))
            .ok_or("Invalid grouping key list")?;
        arguments(body)?
            .into_iter()
            .map(selector)
            .collect::<Result<Vec<_>>>()?
    } else {
        vec![selector(s)?]
    };
    if keys.is_empty() || keys.len() > MAX_GROUP_KEYS {
        return Err("group_by accepts one to four keys".into());
    }
    if keys
        .iter()
        .any(|k| std::mem::discriminant(k) != std::mem::discriminant(&keys[0]))
    {
        return Err("A grouping key list must use only field names or only indices".into());
    }
    if keys.iter().enumerate().any(|(i, k)| keys[..i].contains(k)) {
        return Err("Duplicate grouping selectors are not supported".into());
    }
    Ok(keys)
}
fn descending(s: Option<&&str>) -> Result<bool> {
    match s.copied() {
        None | Some("false") => Ok(false),
        Some("true") => Ok(true),
        _ => Err("descending must be the literal true or false".into()),
    }
}

enum Scalar {
    Number(Decimal),
    String(String),
    Bool(bool),
    Null,
}
impl Scalar {
    fn parse(raw: &str) -> Result<Self> {
        match raw.as_bytes().first() {
            Some(b'"') => serde_json::from_str(raw)
                .map(Self::String)
                .map_err(|_| "Invalid string key".into()),
            Some(b'-' | b'0'..=b'9') => Decimal::parse(raw).map(Self::Number),
            Some(b't') if raw == "true" => Ok(Self::Bool(true)),
            Some(b'f') if raw == "false" => Ok(Self::Bool(false)),
            Some(b'n') if raw == "null" => Ok(Self::Null),
            _ => Err("Grouping/order keys must be scalar values".into()),
        }
    }
    fn kind(&self) -> u8 {
        match self {
            Self::Number(_) => 0,
            Self::String(_) => 1,
            Self::Bool(_) => 2,
            Self::Null => 3,
        }
    }
    fn label(&self, raw: &str) -> String {
        match self {
            Self::String(s) => s.clone(),
            _ => raw.to_owned(),
        }
    }
}
impl Ord for Scalar {
    fn cmp(&self, b: &Self) -> Ordering {
        self.kind().cmp(&b.kind()).then_with(|| match (self, b) {
            (Self::Number(a), Self::Number(b)) => a.cmp(b),
            (Self::String(a), Self::String(b)) => a.cmp(b),
            (Self::Bool(a), Self::Bool(b)) => a.cmp(b),
            _ => Ordering::Equal,
        })
    }
}
impl PartialOrd for Scalar {
    fn partial_cmp(&self, b: &Self) -> Option<Ordering> {
        Some(self.cmp(b))
    }
}
impl PartialEq for Scalar {
    fn eq(&self, b: &Self) -> bool {
        self.cmp(b) == Ordering::Equal
    }
}
impl Eq for Scalar {}

struct Work(usize);
impl Work {
    fn charge(&mut self, cost: usize) -> Result<()> {
        self.0 = self
            .0
            .checked_sub(cost)
            .ok_or("Computed ordering/grouping work limit exceeded")?;
        Ok(())
    }
    fn comparisons(&mut self, rows: usize, max_bytes: usize, factor: usize) -> Result<()> {
        // Conservative worst-case per comparison: longest key may be read in
        // every comparison. Stable sorting and balanced-tree group maps have
        // logarithmic comparisons per row. Charge both map lookup/insert and
        // output label collision checks before starting.
        let log = (usize::BITS - rows.max(1).leading_zeros()) as usize + 2;
        self.charge(
            rows.saturating_mul(log)
                .saturating_mul(max_bytes.max(1))
                .saturating_mul(factor),
        )
    }
}
struct Row<'s> {
    raw: &'s str,
    keys: Vec<(Scalar, &'s str)>,
}

fn field_index(
    source: &str,
    nodes: &[Node],
    children: &[Vec<usize>],
    row: usize,
    key: &Selector,
    budget: &mut Work,
) -> Result<usize> {
    let raw = literal(source, &nodes[row])?;
    match key {
        Selector::Field(name) => {
            if !raw.starts_with('{') {
                return Err("Field keys require an array of objects".into());
            }
            let escaped = name.replace('~', "~0").replace('/', "~1");
            let mut found = None;
            for &i in &children[row] {
                budget.charge(
                    nodes[i]
                        .path
                        .len()
                        .saturating_add(escaped.len())
                        .saturating_add(1),
                )?;
                let suffix = nodes[i]
                    .path
                    .rsplit_once('/')
                    .ok_or("Invalid object member path")?
                    .1;
                if suffix == escaped {
                    if found.replace(i).is_some() {
                        return Err("Ambiguous duplicate record key".into());
                    }
                }
            }
            found.ok_or("Record is missing the requested field".into())
        }
        Selector::Index(index) => {
            if !raw.starts_with('[') {
                return Err("Index keys require an array of arrays".into());
            }
            let len =
                i64::try_from(children[row].len()).map_err(|_| "Array length out of range")?;
            let index = if *index < 0 {
                len.checked_add(*index)
            } else {
                Some(*index)
            }
            .filter(|i| *i >= 0 && *i < len)
            .ok_or("Record array index out of range")? as usize;
            budget.charge(1)?;
            Ok(children[row][index])
        }
    }
}
fn emit_rows(
    out: &mut String,
    rows: impl IntoIterator<Item = usize>,
    data: &[Row<'_>],
) -> Result<()> {
    append(out, "[")?;
    for (i, row) in rows.into_iter().enumerate() {
        if i != 0 {
            append(out, ",")?;
        }
        append(out, data[row].raw)?;
    }
    append(out, "]")
}
fn group_level(
    out: &mut String,
    indices: &[usize],
    data: &[Row<'_>],
    level: usize,
    key_count: usize,
    budget: &mut Work,
) -> Result<()> {
    if level == key_count {
        return emit_rows(out, indices.iter().copied(), data);
    }
    let max_key = indices
        .iter()
        .map(|&i| data[i].keys[level].1.len())
        .max()
        .unwrap_or(0);
    budget.comparisons(indices.len(), max_key, 6)?;
    let mut lookup: BTreeMap<&Scalar, usize> = BTreeMap::new();
    let mut labels = BTreeSet::new();
    let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
    for &i in indices {
        let (key, raw) = &data[i].keys[level];
        let pos = if let Some(&p) = lookup.get(key) {
            p
        } else {
            let label = key.label(raw);
            // Equal numeric values may use different input spellings. Their
            // shared bucket uses the first spelling. Distinct scalar types
            // producing the same object key must not overwrite/group together.
            if !labels.insert(label.clone()) {
                return Err("Distinct group keys have the same JSON object label".into());
            }
            let p = groups.len();
            lookup.insert(key, p);
            groups.push((label, vec![]));
            p
        };
        groups[pos].1.push(i);
    }
    append(out, "{")?;
    for (i, (label, rows)) in groups.into_iter().enumerate() {
        if i != 0 {
            append(out, ",")?;
        }
        let key = serde_json::to_string(&label).map_err(|_| "Cannot encode group key")?;
        append(out, &key)?;
        append(out, ":")?;
        group_level(out, &rows, data, level + 1, key_count, budget)?;
    }
    append(out, "}")
}

pub(super) fn run(
    source: &str,
    nodes: &[Node],
    op: &str,
    arg: &str,
    remaining: &mut usize,
) -> Result<String> {
    let args = arguments(arg)?;
    let (keys, desc) = match op {
        "sorted" if (1..=2).contains(&args.len()) => (vec![], descending(args.get(1))?),
        "sort_by" if (2..=3).contains(&args.len()) => {
            (selectors(args[1], false)?, descending(args.get(2))?)
        }
        "group_by" if args.len() == 2 => (selectors(args[1], true)?, false),
        "min_by" | "max_by" if args.len() == 2 => (selectors(args[1], false)?, false),
        _ => return Err("Unsupported argument count for read-only function".into()),
    };
    let path = args[0];
    singular_query(path)?;
    let found = query_nodes(source, nodes, path)?;
    let [index] = found.as_slice() else {
        return Err("Function path must identify exactly one array".into());
    };
    if !literal(source, &nodes[*index])?.starts_with('[') {
        return Err("Function requires an array".into());
    }
    let mut children = vec![Vec::<usize>::new(); nodes.len()];
    for (i, n) in nodes.iter().enumerate() {
        if let Some(p) = n.parent {
            if p >= i {
                return Err("Invalid source tree".into());
            }
            children[p].push(i);
        }
    }
    let mut budget = Work(*remaining);
    // A duplicate ancestor key is still ambiguous if one branch alone happened
    // to contain the requested final array. Reject the entire path.
    let mut at = *index;
    while let Some(parent) = nodes[at].parent {
        if literal(source, &nodes[parent])?.starts_with('{') {
            let candidate = &nodes[at].path;
            let mut count = 0;
            for &sibling in &children[parent] {
                budget.charge(
                    candidate
                        .len()
                        .saturating_add(nodes[sibling].path.len())
                        .saturating_add(1),
                )?;
                if &nodes[sibling].path == candidate {
                    count += 1;
                }
            }
            if count != 1 {
                return Err("Ambiguous duplicate ancestor key".into());
            }
        }
        at = parent;
    }
    let group = op == "group_by";
    let mut rows = Vec::with_capacity(children[*index].len());
    let mut expected_kind = None;
    let mut max_key = 0usize;
    for &row in &children[*index] {
        let mut row_keys = vec![];
        let raw = literal(source, &nodes[row])?;
        let selected: Vec<_> = if keys.is_empty() {
            vec![row]
        } else {
            keys.iter()
                .map(|key| field_index(source, nodes, &children, row, key, &mut budget))
                .collect::<Result<_>>()?
        };
        for i in selected {
            let key_raw = literal(source, &nodes[i])?;
            budget.charge(key_raw.len().saturating_add(1))?;
            let scalar = Scalar::parse(key_raw)?;
            if !group {
                if scalar.kind() > 1 || expected_kind.is_some_and(|kind| kind != scalar.kind()) {
                    return Err("Ordering requires comparable strings or comparable numbers, without mixed types".into());
                }
                expected_kind = Some(scalar.kind());
            }
            max_key = max_key.max(key_raw.len());
            row_keys.push((scalar, key_raw));
        }
        rows.push(Row {
            raw,
            keys: row_keys,
        });
    }
    let mut order: Vec<_> = (0..rows.len()).collect();
    let mut out = String::new();
    if group {
        group_level(&mut out, &order, &rows, 0, keys.len(), &mut budget)?;
    } else if matches!(op, "min_by" | "max_by") {
        let mut best = *order
            .first()
            .ok_or("Cannot select min/max of an empty array")?;
        budget.comparisons(order.len(), max_key, 1)?;
        for i in order {
            let ord = rows[i].keys[0].0.cmp(&rows[best].keys[0].0);
            if ord
                == if op == "min_by" {
                    Ordering::Less
                } else {
                    Ordering::Greater
                }
            {
                best = i;
            }
        }
        append(&mut out, rows[best].raw)?;
    } else {
        budget.comparisons(order.len(), max_key, 3)?;
        order.sort_by(|&i, &j| {
            let ord = rows[i].keys[0].0.cmp(&rows[j].keys[0].0);
            if desc {
                ord.reverse()
            } else {
                ord
            }
        });
        emit_rows(&mut out, order, &rows)?;
    }
    *remaining = budget.0;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::super::super::{query_result_json, tree, MAX_INPUT};
    use super::*;

    fn execute(source: &str, query: &str) -> Result<String> {
        let before = source.to_owned();
        let nodes = tree(source)?;
        let result = query_result_json(source, &nodes, query)?.ok_or("not computed".into());
        assert_eq!(source, before);
        result
    }

    #[test]
    fn keyed_order_preserves_source_rows_duplicate_members_unicode_and_exact_numbers() {
        let src = r#"{"data, rows":[{"rank,score":9007199254740993,"x":1,"x":2,"name":"\u7532"},{"rank,score":9007199254740992,"name":"乙"},{"rank,score":9007199254740993.00,"name":"丙"}]}"#;
        let first = r#"{"rank,score":9007199254740993,"x":1,"x":2,"name":"\u7532"}"#;
        let second = r#"{"rank,score":9007199254740992,"name":"乙"}"#;
        let third = r#"{"rank,score":9007199254740993.00,"name":"丙"}"#;
        assert_eq!(
            execute(src, "sort_by(@.`data, rows`, `rank,score`)").unwrap(),
            format!("[{second},{first},{third}]")
        );
        assert_eq!(
            execute(src, r#"sort_by(@["data, rows"], "rank,score", true)"#).unwrap(),
            format!("[{first},{third},{second}]")
        );
        assert_eq!(
            execute(src, "min_by(@.`data, rows`, `rank,score`)").unwrap(),
            second
        );
        assert_eq!(
            execute(src, "max_by(@.`data, rows`, `rank,score`)").unwrap(),
            first
        );
        assert_eq!(
            execute(r#"[{"a`b":2},{"a`b":1}]"#, "sort_by(@, `a\\`b`)").unwrap(),
            r#"[{"a`b":1},{"a`b":2}]"#
        );
        // Source array positions and negative indices; equal values retain first occurrence.
        let arrays = r#"[[2,"z"],[1,"\u0061"],[-0.00,"b"]]"#;
        assert_eq!(
            execute(arrays, "sort_by(@, -1)").unwrap(),
            r#"[[1,"\u0061"],[-0.00,"b"],[2,"z"]]"#
        );
        assert_eq!(execute(arrays, "min_by(@, 0)").unwrap(), r#"[-0.00,"b"]"#);
        assert_eq!(execute(arrays, "max_by(@, -2)").unwrap(), r#"[2,"z"]"#);
    }
    #[test]
    fn sorted_homogeneous_numbers_and_strings_preserve_equal_order() {
        let input = r#"[9007199254740993,2.0,2E+0,-0,0.00,9007199254740992]"#;
        assert_eq!(
            execute(input, "sorted(@)").unwrap(),
            r#"[-0,0.00,2.0,2E+0,9007199254740992,9007199254740993]"#
        );
        assert_eq!(
            execute(input, "sorted(@,true)").unwrap(),
            r#"[9007199254740993,9007199254740992,2.0,2E+0,-0,0.00]"#
        );
        assert_eq!(
            execute(r#"["乙","\u0061","a","汉","A"]"#, "sorted(@)").unwrap(),
            r#"["A","\u0061","a","乙","汉"]"#
        );
        assert_eq!(execute("[]", "sorted(@)").unwrap(), "[]");
        assert_eq!(execute("[]", "sort_by(@,name)").unwrap(), "[]");
        assert!(execute("[]", "min_by(@,name)").is_err());
        assert!(execute(r#"[1,"1"]"#, "sorted(@)").is_err());
        assert!(execute("[true,false]", "sorted(@)").is_err());
    }
    #[test]
    fn group_multikey_first_seen_order_exact_values_and_collision_rejection() {
        let rows = r#"[{"g,roup":"\u7532","part":"x","v":-0,"dup":1,"dup":2},{"g,roup":"乙","part":"x","v":9007199254740993},{"g,roup":"甲","part":"y","v":1.00},{"g,roup":"甲","part":"x","v":123456789012345678901234}]"#;
        let expected = r#"{"甲":{"x":[{"g,roup":"\u7532","part":"x","v":-0,"dup":1,"dup":2},{"g,roup":"甲","part":"x","v":123456789012345678901234}],"y":[{"g,roup":"甲","part":"y","v":1.00}]},"乙":{"x":[{"g,roup":"乙","part":"x","v":9007199254740993}]}}"#;
        assert_eq!(
            execute(rows, r#"group_by(@,j`["g,roup","part"]`)"#).unwrap(),
            expected
        );
        assert_eq!(
            execute(rows, r#"group_by(@,["g,roup",`part`])"#).unwrap(),
            expected
        );
        assert_eq!(
            execute(
                r#"[[1,"x"],[2,"y"],[1.00,"x"],[2,"x"]]"#,
                "group_by(@,[-1,0])"
            )
            .unwrap(),
            r#"{"x":{"1":[[1,"x"],[1.00,"x"]],"2":[[2,"x"]]},"y":{"2":[[2,"y"]]}}"#
        );
        assert_eq!(
            execute(r#"[[1e0,"a"],[1,"b"],[-0,"c"],[0.0,"d"]]"#, "group_by(@,0)").unwrap(),
            r#"{"1e0":[[1e0,"a"],[1,"b"]],"-0":[[-0,"c"],[0.0,"d"]]}"#
        );
        assert_eq!(
            execute(r#"[[true],[null],[false]]"#, "group_by(@,0)").unwrap(),
            r#"{"true":[[true]],"null":[[null]],"false":[[false]]}"#
        );
        assert_eq!(
            execute(r#"[[ "a\u002cb" ], [ "a,b" ]]"#, "group_by(@,0)").unwrap(),
            r#"{"a,b":[[ "a\u002cb" ],[ "a,b" ]]}"#
        );
        assert_eq!(execute("[]", "group_by(@,name)").unwrap(), "{}");
        assert!(execute(r#"[[1],["1"]]"#, "group_by(@,0)")
            .unwrap_err()
            .contains("same JSON object label"));
        assert!(execute(r#"[[null],["null"]]"#, "group_by(@,0)").is_err());
    }
    #[test]
    fn ambiguous_missing_mixed_or_nonliteral_keys_reject_without_partial_results() {
        for q in [
            "sort_by(@,x)",
            "min_by(@,x)",
            "max_by(@,x)",
            "group_by(@,x)",
        ] {
            assert!(execute(r#"[{"x":1,"\u0078":2}]"#, q)
                .unwrap_err()
                .contains("duplicate"));
            assert!(execute(r#"[{"other":1}]"#, q).is_err());
            assert!(execute(r#"[{"x":1},[1]]"#, q).is_err());
        }
        for (src, q) in [
            ("[[1],[2]]", "sort_by(@,1)"),
            ("[[1],[2]]", "max_by(@,-2)"),
            (r#"[{"x":1},{"x":"1"}]"#, "sort_by(@,x)"),
            (r#"[{"x":null}]"#, "min_by(@,x)"),
            (r#"[{"x":{}}]"#, "group_by(@,x)"),
            (r#"{"a":{"rows":[1]},"a":{}}"#, "sorted(@.a.rows)"),
            ("[1]", "sorted(@[:])"),
            ("[1]", "sorted(@,1)"),
            ("[[1]]", "sort_by(@,sum(@))"),
            ("[[1]]", "group_by(@, [0,0])"),
            ("[[1]]", "group_by(@, j`[0,0.5]`)"),
            ("[[1]]", "group_by(@, j`[0,{}]`)"),
            ("[[1]]", "group_by(@, [0,name])"),
            ("[[1]]", "group_by(@, [0,1,2,3,4])"),
            ("[[1]]", "sort_by(@,0,false,true)"),
            ("[[1]]", "min_by(@,0,true)"),
            ("[1]", "sorted(@); x = 1"),
            ("[1]", "sorted(@) = 2"),
            ("[[1]]", "sort_by(@,`unterminated)"),
            ("[[1]]", "sort_by(@,0,)"),
        ] {
            assert!(execute(src, q).is_err(), "{q}");
        }
    }
    #[test]
    fn work_and_emitted_output_limits_are_independent() {
        let source = format!(
            "[\"{}\",{}\"short\"]",
            "u".repeat(700_000),
            "\"short\",".repeat(32)
        );
        assert!(source.len() < MAX_INPUT);
        assert!(execute(&source, "sorted(@)")
            .unwrap_err()
            .contains("work limit"));
        let key1 = "x".repeat(120);
        let key2 = "y".repeat(120);
        let skeleton = format!("[{{\"k\":\"{key1}\",\"p\":\"\"}},{{\"k\":\"{key2}\",\"p\":\"\"}}]");
        let source = format!(
            "[{{\"k\":\"{key1}\",\"p\":\"{}\"}},{{\"k\":\"{key2}\",\"p\":\"{}\"}}]",
            "x".repeat(MAX_INPUT - skeleton.len() - 8),
            ""
        );
        assert!(source.len() <= MAX_INPUT);
        assert!(execute(&source, "group_by(@,k)")
            .unwrap_err()
            .contains("1 MiB"));
    }
}
