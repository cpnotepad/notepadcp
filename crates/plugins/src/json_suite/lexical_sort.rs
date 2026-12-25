// SPDX-License-Identifier: MIT
//! Reorder original sibling value spans, not a parsed map. No number or
//! duplicate key is reserialized; surrounding whitespace stays in its slot.
use super::{format_lexemes, query::Decimal, tree, Node, Result};
use std::cmp::Ordering;

enum Key {
    Null,
    Bool(bool),
    Number(Decimal),
    String(String),
    Array(String),
    Object(String),
}
impl Key {
    fn rank(&self) -> u8 {
        match self {
            Self::Null => 0,
            Self::Bool(_) => 1,
            Self::Number(_) => 2,
            Self::String(_) => 3,
            Self::Array(_) => 4,
            Self::Object(_) => 5,
        }
    }
    fn cmp(&self, b: &Self) -> Ordering {
        self.rank().cmp(&b.rank()).then_with(|| match (self, b) {
            (Self::Bool(a), Self::Bool(b)) => a.cmp(b),
            (Self::Number(a), Self::Number(b)) => a.cmp(b),
            (Self::String(a), Self::String(b))
            | (Self::Array(a), Self::Array(b))
            | (Self::Object(a), Self::Object(b)) => a.cmp(b),
            _ => Ordering::Equal,
        })
    }
    fn parse(raw: &str) -> Result<Self> {
        Ok(match raw.as_bytes().first() {
            Some(b'n') => Self::Null,
            Some(b't') => Self::Bool(true),
            Some(b'f') => Self::Bool(false),
            Some(b'"') => Self::String(serde_json::from_str(raw).map_err(|e| e.to_string())?),
            Some(b'[') => Self::Array(format_lexemes(raw, None, false)?),
            Some(b'{') => Self::Object(format_lexemes(raw, None, false)?),
            _ => Self::Number(Decimal::parse(raw)?),
        })
    }
}
pub fn sort_array_source(
    source: &str,
    descending: bool,
    recursive: bool,
    field: &str,
) -> Result<String> {
    let nodes = tree(source)?;
    let root = &nodes[0];
    if !recursive && source.as_bytes().get(root.range.start) != Some(&b'[') {
        return Err("Select an array or enable recursive sort".into());
    }
    if field.len() > 4096 {
        return Err("Array sort field exceeds 4 KiB".into());
    }
    let field = field.replace('~', "~0").replace('/', "~1");
    let mut children = vec![Vec::<usize>::new(); nodes.len()];
    for (i, n) in nodes.iter().enumerate() {
        if let Some(parent) = n.parent {
            children[parent].push(i);
        }
    }
    let mut orders = vec![None; nodes.len()];
    let mut budget = 32 * 1024 * 1024usize;
    for (i, n) in nodes.iter().enumerate() {
        if (!recursive && i != 0)
            || source.as_bytes()[n.range.start] != b'['
            || children[i].len() < 2
        {
            continue;
        }
        let count = children[i].len();
        let levels = (usize::BITS - (count - 1).leading_zeros()) as usize;
        let mut items = Vec::with_capacity(count);
        for &child in &children[i] {
            let at = if field.is_empty() {
                Some(child)
            } else if source.as_bytes()[nodes[child].range.start] == b'{' {
                let mut keys = children[child]
                    .iter()
                    .copied()
                    .filter(|&j| nodes[j].path.rsplit('/').next() == Some(&field));
                let first = keys.next();
                if keys.next().is_some() {
                    return Err("Ambiguous duplicate sort field; choose a unique field".into());
                }
                first
            } else {
                None
            };
            let key = match at {
                Some(at) => {
                    let raw = &source[nodes[at].range.clone()];
                    budget = budget
                        .checked_sub((raw.len() + 1).saturating_mul(levels + 1))
                        .ok_or("Array sorting work limit exceeded; document unchanged")?;
                    Key::parse(raw)?
                }
                None => Key::Null,
            };
            items.push((child, key));
        }
        items.sort_by(|a, b| {
            let ord = a.1.cmp(&b.1);
            if descending {
                ord.reverse()
            } else {
                ord
            }
        });
        orders[i] = Some(items.into_iter().map(|v| v.0).collect::<Vec<_>>());
    }
    fn emit(
        i: usize,
        s: &str,
        nodes: &[Node],
        kids: &[Vec<usize>],
        orders: &[Option<Vec<usize>>],
        out: &mut String,
    ) {
        let n = &nodes[i];
        let mut cursor = n.range.start;
        let order = orders[i].as_deref().unwrap_or(&kids[i]);
        for (&slot, &new) in kids[i].iter().zip(order) {
            let r = &nodes[slot].range;
            out.push_str(&s[cursor..r.start]);
            emit(new, s, nodes, kids, orders, out);
            cursor = r.end;
        }
        out.push_str(&s[cursor..n.range.end]);
    }
    let mut out = String::with_capacity(source.len());
    out.push_str(&source[..root.range.start]);
    emit(0, source, &nodes, &children, &orders, &mut out);
    out.push_str(&source[root.range.end..]);
    debug_assert_eq!(out.len(), source.len());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lossless_sort_stable_numbers_and_duplicate_members() {
        let s = r#"[ {"rank":9007199254740993,"a":1,"a":"\u0061"}, {"rank":9007199254740992,"x":-0}, {"rank":9.007199254740992e15,"k":"b"} ]"#;
        let out = sort_array_source(s, false, false, "rank").unwrap();
        assert_eq!(
            out,
            r#"[ {"rank":9007199254740992,"x":-0}, {"rank":9.007199254740992e15,"k":"b"}, {"rank":9007199254740993,"a":1,"a":"\u0061"} ]"#
        );
        assert_eq!(sort_array_source(&out, false, false, "rank").unwrap(), out);
        assert!(sort_array_source(r#"[{"rank":1,"rank":2},{}]"#, false, false, "rank").is_err());
        assert_eq!(
            sort_array_source("[1e+03, 1e003, -0, 0]", true, false, "").unwrap(),
            "[1e+03, 1e003, -0, 0]"
        );
        assert_eq!(
            sort_array_source(
                "\u{feff}{\"a\": [3,\r\n2], \"a\": [ -1, -4 ]}",
                false,
                true,
                ""
            )
            .unwrap(),
            "\u{feff}{\"a\": [2,\r\n3], \"a\": [ -4, -1 ]}"
        );
    }
}
