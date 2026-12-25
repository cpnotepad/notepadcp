// SPDX-License-Identifier: MIT
//! A bounded, read-only RemesPath-inspired subset returning original node indices.
//! Deliberately does not generate values, execute functions, or modify documents.
use super::{limit, Node, Result, MAX_FRAGMENTS, MAX_NODES};
use std::{cmp::Ordering, collections::BTreeSet};

const MAX_QUERY: usize = 4096;
const MAX_STEPS: usize = 16;
const MAX_SELECTORS: usize = 32;
const MAX_REFERENCE: usize = 8;
const MAX_CLAUSES: usize = 8;
const MAX_WORK: usize = 250_000;
const MAX_BYTES_READ: usize = 8 * 1024 * 1024;
const MAX_REGEX: usize = 1024;
const MAX_REGEX_WORK: usize = 8 * 1024 * 1024;

#[derive(Clone, Debug)]
enum Selector {
    Key(String),
    Index(i64),
    Slice(Option<i64>, Option<i64>, i64),
    All,
}
enum Step {
    Select(Vec<Selector>, bool),
    Descend(Vec<String>, bool),
    Filter(Predicate),
    Project(Vec<Vec<Selector>>),
}
struct Predicate {
    groups: Vec<Vec<Probe>>,
}
struct Probe {
    path: Vec<Selector>,
    test: Test,
}
enum Test {
    Bool(bool),
    Compare(Op, Scalar),
    Regex(regex::Regex),
}
#[derive(Clone, Copy)]
enum Op {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}
enum Scalar {
    Null,
    Bool(bool),
    String(String),
    Number(Decimal),
}
/// Exact decimal comparison, not f64 equality. A number is digits * 10^scale;
/// 'order' is the number of integer digits after accounting for the exponent.
pub(super) struct Decimal {
    negative: bool,
    digits: Vec<u8>,
    order: i64,
}
impl Decimal {
    pub(super) fn parse(raw: &str) -> Result<Self> {
        let (negative, body) = if let Some(n) = raw.strip_prefix('-') {
            (true, n)
        } else {
            (false, raw)
        };
        let (mantissa, exponent) = if let Some(i) = body.find(['e', 'E']) {
            (
                &body[..i],
                body[i + 1..]
                    .parse::<i64>()
                    .map_err(|_| "Decimal exponent exceeds supported comparison bounds")?,
            )
        } else {
            (body, 0)
        };
        let (integer, fraction) = mantissa
            .split_once('.')
            .map_or((mantissa, None), |(a, b)| (a, Some(b)));
        if integer.is_empty()
            || !integer.bytes().all(|b| b.is_ascii_digit())
            || (integer.len() > 1 && integer.starts_with('0'))
            || fraction.is_some_and(|f| f.is_empty() || !f.bytes().all(|b| b.is_ascii_digit()))
        {
            return Err("Invalid JSON number spelling".into());
        }
        let int_len = integer.len() as i64;
        let mut digits = mantissa
            .bytes()
            .filter(|b| b.is_ascii_digit())
            .collect::<Vec<_>>();
        let leading = digits.iter().take_while(|&&b| b == b'0').count();
        if leading == digits.len() {
            return Ok(Self {
                negative: false,
                digits: vec![],
                order: 0,
            });
        }
        let order = int_len
            .checked_sub(leading as i64)
            .and_then(|n| n.checked_add(exponent))
            .ok_or("Decimal exponent exceeds supported comparison bounds")?;
        digits.drain(..leading);
        while digits.last() == Some(&b'0') {
            digits.pop();
        }
        Ok(Self {
            negative,
            digits,
            order,
        })
    }
    pub(super) fn fixed_parts(&self) -> Result<(bool, &[u8], i64)> {
        Ok((
            self.negative,
            &self.digits,
            self.order
                .checked_sub(self.digits.len() as i64)
                .ok_or("Decimal exponent outside aggregate limits")?,
        ))
    }
    pub(super) fn cmp(&self, b: &Self) -> Ordering {
        if self.digits.is_empty() && b.digits.is_empty() {
            return Ordering::Equal;
        }
        if self.negative != b.negative {
            return if self.negative {
                Ordering::Less
            } else {
                Ordering::Greater
            };
        }
        let mag = if self.digits.is_empty() {
            Ordering::Less
        } else if b.digits.is_empty() {
            Ordering::Greater
        } else {
            self.order.cmp(&b.order).then_with(|| {
                self.digits
                    .iter()
                    .copied()
                    .chain(std::iter::repeat(b'0'))
                    .zip(b.digits.iter().copied().chain(std::iter::repeat(b'0')))
                    .take(self.digits.len().max(b.digits.len()))
                    .find_map(|(a, b)| (a != b).then(|| a.cmp(&b)))
                    .unwrap_or(Ordering::Equal)
            })
        };
        if self.negative {
            mag.reverse()
        } else {
            mag
        }
    }
}
impl Scalar {
    fn from_json(raw: &str) -> Result<Self> {
        let raw = raw.trim_matches([' ', '\t', '\r', '\n']);
        match raw {
            "null" => Ok(Self::Null),
            "true" => Ok(Self::Bool(true)),
            "false" => Ok(Self::Bool(false)),
            s if s.starts_with('"') => serde_json::from_str::<String>(s)
                .map(Self::String)
                .map_err(|e| e.to_string()),
            s if matches!(s.as_bytes().first(), Some(b'-' | b'0'..=b'9')) => {
                // Compare the original decimal directly. A strict JSON number can be
                // larger than f64 or i128 and must never be rounded by a Value parser.
                Ok(Self::Number(Decimal::parse(s)?))
            }
            _ => Err("Filter comparisons require scalar JSON values".into()),
        }
    }
    fn compare(&self, b: &Self, op: Op) -> bool {
        let ord = match (self, b) {
            (Self::Null, Self::Null) => Some(Ordering::Equal),
            (Self::Bool(a), Self::Bool(b)) => Some(a.cmp(b)),
            (Self::String(a), Self::String(b)) => Some(a.cmp(b)),
            (Self::Number(a), Self::Number(b)) => Some(a.cmp(b)),
            _ => None,
        };
        use Ordering::*;
        match op {
            Op::Eq => ord == Some(Equal),
            Op::Ne => ord != Some(Equal),
            Op::Lt => ord == Some(Less),
            Op::Le => matches!(ord, Some(Less | Equal)),
            Op::Gt => ord == Some(Greater),
            Op::Ge => matches!(ord, Some(Greater | Equal)),
        }
    }
}
#[derive(Default)]
struct Budget {
    work: usize,
    bytes: usize,
    regex_work: usize,
}
impl Budget {
    fn work(&mut self, n: usize) -> Result<()> {
        self.work = self
            .work
            .checked_add(n)
            .ok_or("Query work limit exceeded")?;
        if self.work > MAX_WORK {
            return Err("Query work limit exceeded".into());
        }
        Ok(())
    }
    fn regex(&mut self, pattern_len: usize, input_len: usize) -> Result<()> {
        let cost = pattern_len.max(1).saturating_mul(input_len.max(1));
        self.regex_work = self
            .regex_work
            .checked_add(cost)
            .ok_or("Regex work limit exceeded")?;
        if self.regex_work > MAX_REGEX_WORK {
            return Err("Regex work limit exceeded".into());
        }
        Ok(())
    }
    fn read(&mut self, n: usize) -> Result<()> {
        self.bytes = self
            .bytes
            .checked_add(n)
            .ok_or("Query source read limit exceeded")?;
        if self.bytes > MAX_BYTES_READ {
            return Err("Query source read limit exceeded".into());
        }
        Ok(())
    }
}

/// Return a quote's decoded text and bytes consumed. Backticks support escaped
/// backtick/backslash plus common string escapes. JSON quotes use the standard parser.
fn quoted(q: &str) -> Result<(String, usize)> {
    let quote = q.chars().next().ok_or("Expected quoted string")?;
    if !matches!(quote, '`' | '"') {
        return Err("Expected quoted string".into());
    }
    let mut escaping = false;
    for (i, c) in q[1..].char_indices() {
        if escaping {
            escaping = false;
            continue;
        }
        if c == '\\' {
            escaping = true;
            continue;
        }
        if c == quote {
            let end = i + 2;
            if quote == '"' {
                return Ok((
                    serde_json::from_str(&q[..end]).map_err(|e| e.to_string())?,
                    end,
                ));
            }
            let mut out = String::new();
            let mut it = q[1..end - 1].chars();
            while let Some(c) = it.next() {
                if c == '\\' {
                    let e = it.next().ok_or("Unterminated escape")?;
                    match e {
                        '`' | '\\' => out.push(e),
                        'n' => out.push('\n'),
                        'r' => out.push('\r'),
                        't' => out.push('\t'),
                        // Retain an unknown escape literally for regex patterns.
                        _ => {
                            out.push('\\');
                            out.push(e)
                        }
                    }
                } else {
                    out.push(c)
                }
            }
            return Ok((out, end));
        }
    }
    Err("Unterminated quoted string".into())
}
fn field(q: &str) -> Result<(String, usize)> {
    if q.starts_with(['`', '"']) {
        return quoted(q);
    }
    let n = q
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
        .count();
    if n == 0 || !(q.as_bytes()[0].is_ascii_alphabetic() || q.as_bytes()[0] == b'_') {
        return Err("Expected field identifier or quoted key".into());
    }
    Ok((q[..n].into(), n))
}
/// Find closing bracket/brace while treating quoted delimiters as literal.
fn section(q: &str) -> Result<(&str, &str)> {
    let first = q.chars().next().ok_or("Expected bracket")?;
    let close = match first {
        '[' => ']',
        '{' => '}',
        _ => return Err("Expected bracket".into()),
    };
    let mut stack = vec![close];
    let mut i = 1;
    while i < q.len() {
        let c = q[i..].chars().next().unwrap();
        if matches!(c, '"' | '`') {
            let (_, n) = quoted(&q[i..])?;
            i += n;
            continue;
        }
        match c {
            '[' | '{' => {
                if stack.len() >= 8 {
                    return Err("Query nesting limit exceeded".into());
                }
                stack.push(if c == '[' { ']' } else { '}' });
            }
            ']' | '}' => {
                if stack.pop() != Some(c) {
                    return Err("Mismatched query bracket".into());
                }
                if stack.is_empty() {
                    return Ok((&q[1..i], &q[i + 1..]));
                }
            }
            _ => {}
        }
        i += c.len_utf8();
    }
    Err("Unterminated query bracket".into())
}
/// Split only at top-level delimiters, respecting quoted strings and nested paths.
fn split_top(s: &str, delim: char, max: usize) -> Result<Vec<&str>> {
    let mut parts = vec![];
    let mut i = 0;
    let mut start = 0;
    while i < s.len() {
        let c = s[i..].chars().next().unwrap();
        if matches!(c, '"' | '`') {
            let (_, n) = quoted(&s[i..])?;
            i += n;
            continue;
        }
        if matches!(c, '[' | '{') {
            let (_, rest) = section(&s[i..])?;
            i = s.len() - rest.len();
            continue;
        }
        if c == delim {
            parts.push(s[start..i].trim());
            if parts.len() >= max {
                return Err("Query selector/condition limit exceeded".into());
            }
            start = i + c.len_utf8();
        }
        i += c.len_utf8();
    }
    parts.push(s[start..].trim());
    if parts.iter().any(|p| p.is_empty()) {
        return Err("Empty query selector or condition".into());
    }
    Ok(parts)
}
fn one_selector(s: &str) -> Result<Selector> {
    let s = s.trim();
    if s == "*" {
        return Ok(Selector::All);
    }
    if s.starts_with(['`', '"']) {
        let (k, n) = field(s)?;
        if n != s.len() {
            return Err("Unexpected text after field".into());
        }
        return Ok(Selector::Key(k));
    }
    if s.contains(':') {
        let p = s.split(':').collect::<Vec<_>>();
        if !(2..=3).contains(&p.len()) {
            return Err("Slice requires start:stop[:step]".into());
        }
        let number = |s: &str| -> Result<Option<i64>> {
            let s = s.trim();
            if s.is_empty() {
                Ok(None)
            } else {
                Ok(Some(
                    s.parse()
                        .map_err(|_| "Slice requires signed integer bounds")?,
                ))
            }
        };
        let step = p
            .get(2)
            .map(|&s| number(s))
            .transpose()?
            .flatten()
            .unwrap_or(1);
        if step == 0 {
            return Err("Slice step cannot be zero".into());
        }
        // Preserve the legacy [:] selector on objects as well as arrays.
        if p.len() == 2 && p[0].trim().is_empty() && p[1].trim().is_empty() {
            return Ok(Selector::All);
        }
        return Ok(Selector::Slice(number(p[0])?, number(p[1])?, step));
    }
    if let Ok(i) = s.parse::<i64>() {
        return Ok(Selector::Index(i));
    }
    let (k, n) = field(s)?;
    if n != s.len() {
        return Err("Unsupported selector syntax".into());
    }
    Ok(Selector::Key(k))
}
fn selectors(s: &str) -> Result<Vec<Selector>> {
    split_top(s, ',', MAX_SELECTORS)?
        .into_iter()
        .map(one_selector)
        .collect()
}
/// A projection and filter reference may only dereference fixed existing keys or array indexes.
fn reference(q: &str) -> Result<(Vec<Selector>, &str)> {
    let mut q = q.strip_prefix('@').ok_or("Reference must begin with @")?;
    let mut refs = vec![];
    loop {
        q = q.trim_start();
        if let Some(t) = q.strip_prefix('.') {
            let (k, n) = field(t)?;
            refs.push(Selector::Key(k));
            q = &t[n..];
        } else if q.starts_with('[') {
            let (inner, rest) = section(q)?;
            let s = one_selector(inner)?;
            if !matches!(s, Selector::Key(_) | Selector::Index(_)) {
                return Err("Reference allows only fixed fields and indexes".into());
            }
            refs.push(s);
            q = rest;
        } else {
            break;
        }
        if refs.len() > MAX_REFERENCE {
            return Err("Reference depth limit exceeded".into());
        }
    }
    Ok((refs, q))
}
fn scalar_literal(s: &str) -> Result<Scalar> {
    if s.starts_with('`') {
        let (value, n) = quoted(s)?;
        if n != s.len() {
            return Err("Unexpected text after string literal".into());
        }
        Ok(Scalar::String(value))
    } else {
        Scalar::from_json(s)
    }
}
fn probe(s: &str) -> Result<Probe> {
    let s = s.trim();
    let (negated, s) = if let Some(q) = s.strip_prefix('!') {
        (true, q.trim_start())
    } else {
        (false, s)
    };
    let (path, tail) = reference(s)?;
    let tail = tail.trim();
    let test = if tail.is_empty() {
        Test::Bool(!negated)
    } else {
        if negated {
            return Err("Negation is supported only for a bare boolean field".into());
        }
        if let Some(pattern) = tail.strip_prefix("=~") {
            let pattern = pattern.trim();
            let pattern = pattern.strip_prefix('g').unwrap_or(pattern);
            let (regex, n) = quoted(pattern)?;
            if n != pattern.len() || regex.len() > MAX_REGEX {
                return Err(
                    "Regular expression must be a quoted pattern of at most 1024 bytes".into(),
                );
            }
            let re = regex::RegexBuilder::new(&regex)
                .size_limit(256 * 1024)
                .dfa_size_limit(256 * 1024)
                .build()
                .map_err(|e| e.to_string())?;
            Test::Regex(re)
        } else {
            let (op, arg) = [
                ("==", Op::Eq),
                ("!=", Op::Ne),
                ("<=", Op::Le),
                (">=", Op::Ge),
                ("<", Op::Lt),
                (">", Op::Gt),
            ]
            .into_iter()
            .find_map(|(op, kind)| tail.strip_prefix(op).map(|arg| (kind, arg.trim())))
            .ok_or("Unsupported filter comparison")?;
            Test::Compare(op, scalar_literal(arg)?)
        }
    };
    Ok(Probe { path, test })
}
fn predicate(s: &str) -> Result<Predicate> {
    let mut total = 0;
    let mut groups = vec![];
    for group in split_top(s, '|', MAX_CLAUSES)? {
        let mut terms = vec![];
        for clause in split_top(group, '&', MAX_CLAUSES)? {
            total += 1;
            if total > MAX_CLAUSES {
                return Err("Query condition limit exceeded".into());
            }
            terms.push(probe(clause)?);
        }
        groups.push(terms);
    }
    Ok(Predicate { groups })
}
fn parse_query(query: &str) -> Result<Vec<Step>> {
    let query = query.trim();
    if query.len() > MAX_QUERY || !query.starts_with('@') {
        return Err("Query must begin with @ and be at most 4096 bytes".into());
    }
    let mut q = &query[1..];
    let mut steps = vec![];
    while !q.trim().is_empty() {
        q = q.trim_start();
        if steps.len() >= MAX_STEPS {
            return Err("Query supports up to 16 steps".into());
        }
        if let Some(rest) = q.strip_prefix("..") {
            if let Some(rest) = rest.strip_prefix('*') {
                steps.push(Step::Descend(vec![], true));
                q = rest;
            } else if rest.starts_with('[') {
                let (inner, tail) = section(rest)?;
                let keys = selectors(inner)?
                    .into_iter()
                    .map(|s| {
                        if let Selector::Key(k) = s {
                            Ok(k)
                        } else {
                            Err("Recursive selection supports keys or ..*")
                        }
                    })
                    .collect::<std::result::Result<Vec<_>, _>>()?;
                steps.push(Step::Descend(keys, false));
                q = tail;
            } else {
                let (k, n) = field(rest)?;
                steps.push(Step::Descend(vec![k], false));
                q = &rest[n..];
            }
        } else if q.starts_with('{') {
            let (inner, rest) = section(q)?;
            let paths = split_top(inner, ',', MAX_SELECTORS)?
                .into_iter()
                .map(|p| {
                    let (path, tail) = reference(p)?;
                    if !tail.trim().is_empty() {
                        return Err("Projection only supports original source references".into());
                    }
                    Ok(path)
                })
                .collect::<Result<Vec<_>>>()?;
            steps.push(Step::Project(paths));
            q = rest;
        } else {
            let (negated, rest) = if let Some(rest) = q.strip_prefix('!') {
                (true, rest)
            } else {
                (false, q)
            };
            if let Some(rest) = rest.strip_prefix('.') {
                let (selector, n) = if rest.starts_with('*') {
                    (Selector::All, 1)
                } else {
                    let (k, n) = field(rest)?;
                    (Selector::Key(k), n)
                };
                steps.push(Step::Select(vec![selector], negated));
                q = &rest[n..];
            } else if rest.starts_with('[') {
                let (inner, tail) = section(rest)?;
                let inner = inner.trim();
                if inner.starts_with('@') || inner.starts_with("!@") {
                    if negated {
                        return Err("Negated indexing does not support a filter".into());
                    }
                    steps.push(Step::Filter(predicate(inner)?));
                } else {
                    steps.push(Step::Select(selectors(inner)?, negated))
                }
                q = tail;
            } else {
                return Err("Unsupported query syntax; only source selectors, filters and direct reference projections are allowed".into());
            }
        }
    }
    Ok(steps)
}
fn index(i: i64, n: usize) -> Option<usize> {
    let n = n as i128;
    let i = i as i128;
    let i = if i < 0 { n + i } else { i };
    (0 <= i && i < n).then_some(i as usize)
}
fn slice(n: usize, start: Option<i64>, stop: Option<i64>, step: i64) -> Vec<usize> {
    let n = n as i128;
    let step = step as i128;
    let positive = step > 0;
    let bound = |v: Option<i64>, default: i128| {
        let Some(v) = v else { return default };
        let v = v as i128;
        let v = if v < 0 { n + v } else { v };
        if positive {
            v.clamp(0, n)
        } else {
            v.clamp(-1, n - 1)
        }
    };
    let mut i = bound(start, if positive { 0 } else { n - 1 });
    let end = bound(stop, if positive { n } else { -1 });
    let mut out = vec![];
    while if positive { i < end } else { i > end } {
        out.push(i as usize);
        i += step;
    }
    out
}
fn key_path(base: &str, key: &str) -> String {
    format!("{}/{}", base, key.replace('~', "~0").replace('/', "~1"))
}
struct Tree<'a> {
    source: &'a str,
    nodes: &'a [Node],
    children: Vec<Vec<usize>>,
}
impl<'a> Tree<'a> {
    fn new(source: &'a str, nodes: &'a [Node]) -> Result<Self> {
        limit(source)?;
        if nodes.is_empty() || nodes.len() > MAX_NODES || nodes[0].parent.is_some() {
            return Err("Invalid tree size or root".into());
        }
        let mut children = vec![vec![]; nodes.len()];
        for (i, n) in nodes.iter().enumerate() {
            if n.range.is_empty() || source.get(n.range.clone()).is_none() {
                return Err("Invalid tree source range".into());
            }
            if let Some(p) = n.parent {
                if p >= i
                    || nodes[p].range.start > n.range.start
                    || nodes[p].range.end < n.range.end
                {
                    return Err("Invalid tree parent".into());
                }
                children[p].push(i);
            } else if i != 0 {
                return Err("Invalid tree root".into());
            }
        }
        Ok(Self {
            source,
            nodes,
            children,
        })
    }
    fn raw(&self, i: usize) -> &str {
        &self.source[self.nodes[i].range.clone()]
    }
    fn kind(&self, i: usize) -> u8 {
        self.raw(i).as_bytes()[0]
    }
    fn extract(&self, i: usize, selector: &Selector, b: &mut Budget) -> Result<Vec<usize>> {
        b.work(1)?;
        let c = &self.children[i];
        match selector {
            Selector::All => {
                b.work(c.len())?;
                Ok(c.clone())
            }
            Selector::Key(k) if self.kind(i) == b'{' => {
                b.work(c.len())?;
                let wanted = key_path(&self.nodes[i].path, k);
                b.read(wanted.len().saturating_mul(c.len()))?;
                Ok(c.iter()
                    .copied()
                    .filter(|&j| self.nodes[j].path == wanted)
                    .collect())
            }
            Selector::Index(idx) if self.kind(i) == b'[' => {
                Ok(index(*idx, c.len()).map(|i| vec![c[i]]).unwrap_or_default())
            }
            Selector::Slice(start, stop, step) if self.kind(i) == b'[' => {
                let selected = slice(c.len(), *start, *stop, *step);
                b.work(selected.len())?;
                Ok(selected.into_iter().map(|i| c[i]).collect())
            }
            _ => Ok(vec![]),
        }
    }
    fn resolve(&self, i: usize, path: &[Selector], b: &mut Budget) -> Result<Vec<usize>> {
        let mut active = vec![i];
        for selector in path {
            let mut out = Nodes::default();
            for i in active {
                for j in self.extract(i, selector, b)? {
                    out.push(j)?
                }
            }
            active = out.ordered;
        }
        Ok(active)
    }
    fn test(&self, i: usize, probe: &Probe, b: &mut Budget) -> Result<bool> {
        for j in self.resolve(i, &probe.path, b)? {
            b.work(1)?;
            if matches!(self.kind(j), b'{' | b'[') {
                continue;
            }
            let raw = self.raw(j);
            b.read(raw.len())?;
            let value = Scalar::from_json(raw)?;
            let matched = match &probe.test {
                Test::Bool(expected) => matches!(value,Scalar::Bool(v) if v==*expected),
                Test::Compare(op, literal) => value.compare(literal, *op),
                Test::Regex(re) => {
                    if let Scalar::String(s) = value {
                        b.read(s.len())?;
                        b.regex(re.as_str().len(), s.len())?;
                        re.is_match(&s)
                    } else {
                        false
                    }
                }
            };
            // Each duplicate property is independently evaluated by original
            // node index; any matching occurrence satisfies this probe.
            if matched {
                return Ok(true);
            }
        }
        Ok(false)
    }
    fn matches(&self, i: usize, p: &Predicate, b: &mut Budget) -> Result<bool> {
        for group in &p.groups {
            let mut valid = true;
            for probe in group {
                if !self.test(i, probe, b)? {
                    valid = false;
                    break;
                }
            }
            if valid {
                return Ok(true);
            }
        }
        Ok(false)
    }
    fn filter(&self, i: usize, p: &Predicate, b: &mut Budget, out: &mut Nodes) -> Result<()> {
        let has_path = p.groups.iter().flatten().any(|p| !p.path.is_empty());
        if self.kind(i) == b'[' || self.kind(i) == b'{' && !has_path {
            for &j in &self.children[i] {
                b.work(1)?;
                if self.matches(j, p, b)? {
                    out.push(j)?
                }
            }
        } else if self.matches(i, p, b)? {
            out.push(i)?
        }
        Ok(())
    }
    fn descend(
        &self,
        i: usize,
        keys: &[String],
        scalars: bool,
        b: &mut Budget,
        out: &mut Nodes,
    ) -> Result<()> {
        let mut todo = self.children[i].iter().rev().copied().collect::<Vec<_>>();
        while let Some(j) = todo.pop() {
            b.work(1)?;
            if scalars {
                if !matches!(self.kind(j), b'{' | b'[') {
                    out.push(j)?
                }
            } else if let Some(p) = self.nodes[j].parent {
                if self.kind(p) == b'{' {
                    b.work(keys.len())?;
                    for k in keys {
                        let wanted = key_path(&self.nodes[p].path, k);
                        b.read(wanted.len())?;
                        if self.nodes[j].path == wanted {
                            out.push(j)?;
                            break;
                        }
                    }
                }
            }
            todo.extend(self.children[j].iter().rev().copied());
        }
        Ok(())
    }
}
#[derive(Default)]
struct Nodes {
    ordered: Vec<usize>,
    seen: BTreeSet<usize>,
}
impl Nodes {
    fn push(&mut self, i: usize) -> Result<()> {
        if self.seen.insert(i) {
            if self.ordered.len() >= MAX_FRAGMENTS {
                return Err("Query returned more than 2048 nodes".into());
            }
            self.ordered.push(i)
        }
        Ok(())
    }
}
/// Supported source selectors are documented in official-plugins/README.md.
/// Explicitly no functions, arbitrary expressions, synthesized projection
/// objects, arithmetic, external data, assignment or generic execution.
pub(super) fn singular_query(q: &str) -> Result<()> {
    if parse_query(q)?.iter().all(|s| matches!(s, Step::Select(xs, false) if xs.len() == 1 && matches!(&xs[0], Selector::Key(_) | Selector::Index(_)))) {
        Ok(())
    } else {
        Err("Computed functions take one array/object addressed by @, a single key, or an index path (no wildcard/filter)".into())
    }
}
pub fn query_nodes(source: &str, nodes: &[Node], query: &str) -> Result<Vec<usize>> {
    let tree = Tree::new(source, nodes)?;
    let steps = parse_query(query)?;
    let mut active = vec![0];
    let mut b = Budget::default();
    for step in steps {
        let mut result = Nodes::default();
        for i in active {
            b.work(1)?;
            match &step {
                Step::Select(selectors, negated) => {
                    if *negated {
                        let mut excluded = BTreeSet::new();
                        for selector in selectors {
                            excluded.extend(tree.extract(i, selector, &mut b)?)
                        }
                        b.work(tree.children[i].len())?;
                        for &j in &tree.children[i] {
                            if !excluded.contains(&j) {
                                result.push(j)?
                            }
                        }
                    } else {
                        for selector in selectors {
                            for j in tree.extract(i, selector, &mut b)? {
                                result.push(j)?
                            }
                        }
                    }
                }
                Step::Descend(keys, scalars) => {
                    tree.descend(i, keys, *scalars, &mut b, &mut result)?
                }
                Step::Filter(p) => tree.filter(i, p, &mut b, &mut result)?,
                Step::Project(paths) => {
                    for path in paths {
                        for j in tree.resolve(i, path, &mut b)? {
                            result.push(j)?
                        }
                    }
                }
            }
        }
        active = result.ordered;
    }
    Ok(active)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json_suite::{jsonc_view, tree};
    fn values<'a>(src: &'a str, q: &str) -> Vec<&'a str> {
        let nodes = tree(src).unwrap();
        query_nodes(src, &nodes, q)
            .unwrap()
            .into_iter()
            .map(|i| &src[nodes[i].range.clone()])
            .collect()
    }
    #[test]
    fn indices_slices_wildcards_and_key_lists() {
        let s = r#"{"list":[0,1,2,3,4,5],"dup":2,"dup":3,"한글":"é","x]y":true,"a`b":9}"#;
        assert_eq!(values(s, "@.list[-1,1:4:2,1]"), vec!["5", "1", "3"]);
        assert_eq!(values(s, "@.list[::-2]"), vec!["5", "3", "1"]);
        assert_eq!(values(s, "@.list[-9:99:3]"), vec!["0", "3"]);
        assert!(values(s, "@.list[-9]").is_empty());
        assert!(values(s, "@.list[1:-1:-1]").is_empty());
        assert_eq!(values(s, "@.list![1,-2:]"), vec!["0", "2", "3"]);
        assert_eq!(
            values(s, "@[dup,`한글`,`x]y`]"),
            vec!["2", "3", r#""é""#, "true"]
        );
        assert_eq!(values(s, r#"@[`a\`b`]"#), vec!["9"]);
        assert_eq!(values(s, "@.list[*]").len(), 6);
        assert_eq!(values(s, "@.*").len(), 6);
        assert_eq!(values(s, "@..dup"), vec!["2", "3"]);
        assert_eq!(values(s, "@..*").len(), 11);
        assert!(values("[]", "@[:: -1]").is_empty());
    }
    #[test]
    fn strict_filters_compare_numbers_beyond_native_range_without_rounding() {
        let s = r#"[{"n":1e999},{"n":1e998},{"n":-9e999},{"n":0}]"#;
        assert_eq!(values(s, "@[@.n >= 10e998].n"), vec!["1e999"]);
        assert_eq!(values(s, "@[@.n < -1e990].n"), vec!["-9e999"]);
        for invalid in ["01", "1e", "1e++3", "-.2", "1.", "1e999999999999999999999"] {
            assert!(Scalar::from_json(invalid).is_err(), "{invalid}");
        }
    }
    #[test]
    fn exact_numeric_boolean_and_string_predicates() {
        let s = r#"[
            {"name":"甲","active":false,"active":true,"n":9007199254740993,"meta":{"ok":true}},
            {"name":"乙","active":true,"n":9007199254740992.0,"meta":{"ok":false}},
            {"name":"丙","active":false,"n":9007199254740994,"meta":{"ok":true}}
        ]"#;
        assert_eq!(
            values(s, "@[@.active & @.n >= 9007199254740993].name"),
            vec![r#""甲""#]
        );
        assert_eq!(
            values(s, "@[@.meta.ok & @.n > 9007199254740993].name"),
            vec![r#""丙""#]
        );
        assert_eq!(
            values(s, "@[@.name == `乙` | @.n < 0].name"),
            vec![r#""乙""#]
        );
        assert_eq!(
            values(s, "@[@.name == \"甲\"].active"),
            vec!["false", "true"]
        );
        assert_eq!(values(s, "@[:][@.active].name"), vec![r#""甲""#, r#""乙""#]);
        assert_eq!(
            values("[0,-0,0.0001,-0.0001,1e2,100.0]", "@[@ == 0]"),
            vec!["0", "-0"]
        );
        assert_eq!(
            values("[1e2,100.0,100.01,99.999]", "@[@ == 100]"),
            vec!["1e2", "100.0"]
        );
        assert_eq!(values("[-10,-2,0,2]", "@[@ < -2]"), vec!["-10"]);
        assert_eq!(values("[true,false,null]", "@[@ == false]"), vec!["false"]);
        assert_eq!(values("[1,2,3]", "@[:][@ < 3]"), vec!["1", "2"]);
        assert_eq!(
            values(r#"[{"a]b":true},{"a]b":false}]"#, "@[@.`a]b`].`a]b`"),
            vec!["true"]
        );
    }
    #[test]
    fn source_projections_and_jsonc_offsets() {
        let src = "/*注*/ [ { \"名\":\"甲\",\"id\":1,},//keep\n{ \"名\":\"乙\",\"id\":2,},]";
        let clean = jsonc_view(src).unwrap();
        let nodes = tree(&clean).unwrap();
        let ids = query_nodes(&clean, &nodes, "@[::-1]{@.`名`,@.id}").unwrap();
        assert_eq!(
            ids.iter()
                .map(|&i| &src[nodes[i].range.clone()])
                .collect::<Vec<_>>(),
            vec![r#""乙""#, "2", r#""甲""#, "1"]
        );
        assert_eq!(
            values(r#"{"outer":{"a":1,"b":2}}"#, "@{ @.outer.a, @.outer.b }"),
            vec!["1", "2"]
        );
    }
    #[test]
    fn regex_and_pathological_inputs_are_bounded() {
        let s = r#"["","x","xx",1]"#;
        assert_eq!(values(s, "@[@ =~ g`^$`]"), vec![r#""""#]);
        assert_eq!(
            values(s, "@[@ =~ g`^`]"),
            vec![r#""""#, r#""x""#, r#""xx""#]
        );
        let nodes = tree(s).unwrap();
        for q in [
            "@[::0]",
            "@[1,]",
            "@..[1]",
            "@.foo()",
            "@{len(@)}",
            "@{name:@.x}",
            "@[@ =~ g`(?=x)`]",
            "@[@ =~ g`[`]",
            "@[@ == 1 && @ == 2]",
            "@[@.a ** 2 > 1]",
            "@[@ == j`[1]`]",
            "@.x = 1",
            "@[:",
        ] {
            assert!(
                query_nodes(s, &nodes, q).is_err(),
                "unexpected acceptance: {q}"
            );
        }
        let too_many = format!("@{}", ".a".repeat(MAX_STEPS + 1));
        assert!(query_nodes(s, &nodes, &too_many).is_err());
        let too_many = format!("@[{}]", vec!["1"; MAX_SELECTORS + 1].join(","));
        assert!(query_nodes(s, &nodes, &too_many).is_err());
        let too_many = format!("@[{}]", vec!["@ == 1"; MAX_CLAUSES + 1].join(" & "));
        assert!(query_nodes(s, &nodes, &too_many).is_err());
        let large = format!("[{}]", vec!["0"; MAX_FRAGMENTS + 1].join(","));
        let t = tree(&large).unwrap();
        assert!(query_nodes(&large, &t, "@[*]").is_err());
        for invalid in ["abc", "+1", "01", "1.", "1.2.3", "1e", "1e2e3"] {
            assert!(Decimal::parse(invalid).is_err());
        }
        assert_eq!(
            Decimal::parse("18446744073709551616000001")
                .unwrap()
                .cmp(&Decimal::parse("18446744073709551616000000").unwrap()),
            Ordering::Greater
        );
        let mut b = Budget::default();
        assert!(b.regex(1024, MAX_REGEX_WORK / 1024 + 1).is_err());
        let mut b = Budget::default();
        assert!(b.work(MAX_WORK + 1).is_err());
        assert!(b.read(MAX_BYTES_READ + 1).is_err());
        let mut broken = nodes.clone();
        broken[1].parent = Some(1);
        assert!(query_nodes(s, &broken, "@[*]").is_err());
    }
}
