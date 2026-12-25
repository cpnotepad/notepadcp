// SPDX-License-Identifier: MIT
//! A bounded, read-only expression subset; no variables, execution or assignment.
use super::{
    computed::{legacy_result, AGGREGATE_WORK},
    query::{singular_query, Decimal},
    query_nodes, tree, Node, Result, MAX_INPUT, MAX_NODES,
};
use num_bigint::BigInt;
use std::cmp::Ordering;

const LIMIT: usize = 256;
const DEPTH: usize = 48;
const WORK: usize = 4 * MAX_INPUT;
const NUM_LIMIT: usize = 256;

#[derive(Debug)]
enum Expr {
    Literal(String),
    Path(String),
    Array(Vec<Expr>),
    Object(Vec<(String, Expr)>),
    Call(String, Vec<Expr>),
    Unary(&'static str, Box<Expr>),
    Binary(&'static str, Box<Expr>, Box<Expr>),
}
struct Parser<'a> {
    s: &'a str,
    pos: usize,
    count: usize,
}
impl<'a> Parser<'a> {
    fn rest(&self) -> &'a str {
        &self.s[self.pos..]
    }
    fn ws(&mut self) {
        self.pos += self.rest().len() - self.rest().trim_start().len();
    }
    fn eat(&mut self, s: &str) -> bool {
        self.ws();
        if self.rest().starts_with(s) {
            self.pos += s.len();
            true
        } else {
            false
        }
    }
    fn expect(&mut self, s: &str) -> Result<()> {
        if self.eat(s) {
            Ok(())
        } else {
            Err(format!("Expected {s} at byte {}", self.pos))
        }
    }
    fn word(&mut self) -> &'a str {
        self.ws();
        let start = self.pos;
        while self
            .rest()
            .as_bytes()
            .first()
            .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
        {
            self.pos += 1;
        }
        &self.s[start..self.pos]
    }
    fn quoted(&mut self) -> Result<String> {
        self.ws();
        let start = self.pos;
        let q = *self.rest().as_bytes().first().ok_or("Expected string")?;
        if q != b'"' && q != b'`' {
            return Err("Expected quoted string".into());
        }
        self.pos += 1;
        let mut decoded = String::new();
        while let Some(c) = self.rest().chars().next() {
            self.pos += c.len_utf8();
            if c as u32 == q as u32 {
                return if q == b'"' {
                    serde_json::from_str::<String>(&self.s[start..self.pos])
                        .map_err(|e| e.to_string())
                } else {
                    Ok(decoded)
                };
            }
            if c == '\\' {
                let n = self
                    .rest()
                    .chars()
                    .next()
                    .ok_or("Incomplete string escape")?;
                self.pos += n.len_utf8();
                if q == b'`' {
                    match n {
                        '`' | '\\' => decoded.push(n),
                        'n' => decoded.push('\n'),
                        'r' => decoded.push('\r'),
                        't' => decoded.push('\t'),
                        _ => {
                            decoded.push('\\');
                            decoded.push(n);
                        }
                    }
                }
            } else if q == b'`' {
                decoded.push(c);
            }
        }
        Err("Unterminated string".into())
    }
    fn list(&mut self, end: &str, depth: usize) -> Result<Vec<Expr>> {
        let mut v = Vec::new();
        if self.eat(end) {
            return Ok(v);
        }
        loop {
            v.push(self.expr(0, depth + 1)?);
            if self.eat(end) {
                return Ok(v);
            }
            self.expect(",")?;
        }
    }
    fn path(&mut self) -> Result<Expr> {
        let start = self.pos;
        self.pos += 1;
        loop {
            let before = self.pos;
            if self.eat(".") {
                self.ws();
                if self.rest().starts_with(['"', '`']) {
                    self.quoted()?;
                } else if self.word().is_empty() {
                    return Err("Expression path requires a single field".into());
                }
            } else if self.eat("[") {
                self.ws();
                if self.rest().starts_with(['"', '`']) {
                    self.quoted()?;
                } else {
                    self.eat("-");
                    if self.word().is_empty() {
                        return Err("Expression path requires single key or index".into());
                    }
                }
                self.expect("]")?;
            } else {
                self.pos = before;
                break;
            }
        }
        let raw = &self.s[start..self.pos];
        singular_query(raw)?;
        Ok(Expr::Path(raw.to_owned()))
    }
    fn atom(&mut self, depth: usize) -> Result<Expr> {
        self.ws();
        let r = self.rest();
        if self.eat("(") {
            let e = self.expr(0, depth + 1)?;
            self.expect(")")?;
            return Ok(e);
        }
        if self.eat("[") {
            return Ok(Expr::Array(self.list("]", depth)?));
        }
        if self.eat("{") {
            let mut v = Vec::new();
            if self.eat("}") {
                return Ok(Expr::Object(v));
            }
            loop {
                let key = self.quoted()?;
                self.expect(":")?;
                v.push((key, self.expr(0, depth + 1)?));
                if self.eat("}") {
                    return Ok(Expr::Object(v));
                }
                self.expect(",")?;
            }
        }
        if r.starts_with('@') {
            return self.path();
        }
        if r.starts_with(['"', '`']) {
            return Ok(Expr::Literal(json_string(&self.quoted()?)?));
        }
        if r.starts_with("j`") {
            self.pos += 1;
            let raw = self.quoted()?;
            tree(&raw)?;
            return Ok(Expr::Literal(raw));
        }
        if r.as_bytes().first().is_some_and(u8::is_ascii_digit) {
            let start = self.pos;
            while self
                .rest()
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_digit)
            {
                self.pos += 1;
            }
            if self.eat(".") {
                while self
                    .rest()
                    .as_bytes()
                    .first()
                    .is_some_and(u8::is_ascii_digit)
                {
                    self.pos += 1;
                }
            }
            if self.rest().starts_with(['e', 'E']) {
                self.pos += 1;
                if self.rest().starts_with(['+', '-']) {
                    self.pos += 1;
                }
                while self
                    .rest()
                    .as_bytes()
                    .first()
                    .is_some_and(u8::is_ascii_digit)
                {
                    self.pos += 1;
                }
            }
            let n = &self.s[start..self.pos].trim();
            Decimal::parse(n)?;
            return Ok(Expr::Literal(n.to_string()));
        }
        let word = self.word();
        if matches!(word, "true" | "false" | "null") {
            return Ok(Expr::Literal(word.into()));
        }
        if word.is_empty() {
            return Err(format!("Expected expression at byte {}", self.pos));
        }
        self.expect("(")?;
        Ok(Expr::Call(word.to_owned(), self.list(")", depth)?))
    }
    fn expr(&mut self, min: u8, depth: usize) -> Result<Expr> {
        self.count += 1;
        if depth > DEPTH || self.count > LIMIT {
            return Err("Expression complexity exceeds limit".into());
        }
        self.ws();
        let unary = if self.eat("-") {
            Some("-")
        } else if self.eat("+") {
            Some("+")
        } else if self.rest().strip_prefix("not").is_some_and(|r| {
            !r.as_bytes()
                .first()
                .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
        }) {
            self.pos += 3;
            Some("not")
        } else {
            None
        };
        let mut left = if let Some(op) = unary {
            Expr::Unary(op, Box::new(self.expr(5, depth + 1)?))
        } else {
            self.atom(depth)?
        };
        loop {
            self.ws();
            let Some((op, p)) = [
                ("**", 6),
                ("//", 4),
                ("==", 2),
                ("!=", 2),
                ("<=", 2),
                (">=", 2),
                ("&", 1),
                ("|", 1),
                ("^", 1),
                ("<", 2),
                (">", 2),
                ("+", 3),
                ("-", 3),
                ("*", 4),
                ("/", 4),
                ("%", 4),
            ]
            .into_iter()
            .find(|(op, _)| self.rest().starts_with(op)) else {
                break;
            };
            if p < min {
                break;
            }
            self.pos += op.len();
            let right = self.expr(if op == "**" { p } else { p + 1 }, depth + 1)?;
            left = Expr::Binary(op, Box::new(left), Box::new(right));
        }
        Ok(left)
    }
}
fn json_string(s: &str) -> Result<String> {
    serde_json::to_string(s).map_err(|e| e.to_string())
}
fn join(parts: impl Iterator<Item = String>, open: &str, close: &str) -> Result<String> {
    let mut out = open.to_owned();
    for (i, p) in parts.enumerate() {
        if p.len() + 2 > MAX_INPUT.saturating_sub(out.len()) {
            return Err("Expression output exceeds 1 MiB".into());
        }
        if i > 0 {
            out.push(',');
        }
        out.push_str(&p);
    }
    out.push_str(close);
    Ok(out)
}
fn numeric(s: &str) -> Result<(BigInt, i64)> {
    let d = Decimal::parse(match s {
        "true" => "1",
        "false" => "0",
        _ => s,
    })?;
    let (neg, digits, scale) = d.fixed_parts()?;
    if digits.len() > NUM_LIMIT || scale.unsigned_abs() > NUM_LIMIT as u64 {
        return Err("Arithmetic supports at most 256 significant digits and scale ±256".into());
    }
    let n = BigInt::parse_bytes(digits, 10).unwrap_or_default();
    Ok((if neg { -n } else { n }, scale))
}
fn ten(n: i64) -> BigInt {
    BigInt::from(10).pow(n as u32)
}
fn number(mut n: BigInt, mut scale: i64) -> Result<String> {
    if n == BigInt::default() {
        return Ok("0".into());
    }
    while &n % 10u32 == BigInt::default() {
        n /= 10u32;
        scale += 1;
    }
    let s = n.to_str_radix(10);
    let (sign, d) = s.strip_prefix('-').map_or(("", s.as_str()), |d| ("-", d));
    if d.len() > NUM_LIMIT || scale.unsigned_abs() > NUM_LIMIT as u64 {
        return Err("Exact arithmetic result exceeds decimal bounds".into());
    }
    if scale >= 0 {
        return Ok(format!("{sign}{d}{}", "0".repeat(scale as usize)));
    }
    let cut = d.len() as i64 + scale;
    Ok(if cut > 0 {
        format!("{sign}{}.{}", &d[..cut as usize], &d[cut as usize..])
    } else {
        format!("{sign}0.{}{d}", "0".repeat((-cut) as usize))
    })
}
fn truth(s: &str) -> Result<bool> {
    Ok(match s.trim() {
        "null" | "false" | "[]" | "{}" => false,
        "true" => true,
        s if s.starts_with('"') => !serde_json::from_str::<String>(s)
            .map_err(|e| e.to_string())?
            .is_empty(),
        s if s.starts_with(['[', '{']) => !s[1..].trim_start().starts_with([']', '}']),
        s => !Decimal::parse(s)?.fixed_parts()?.1.is_empty(),
    })
}
fn binary(op: &str, a: &str, b: &str) -> Result<String> {
    let a = a.trim();
    let b = b.trim();
    if matches!(op, "&" | "|" | "^")
        && matches!(a, "true" | "false")
        && matches!(b, "true" | "false")
    {
        return Ok(match op {
            "&" => a == "true" && b == "true",
            "|" => a == "true" || b == "true",
            _ => a != b,
        }
        .to_string());
    }
    if a.starts_with('"') && b.starts_with('"') {
        let x = serde_json::from_str::<String>(a).map_err(|e| e.to_string())?;
        let y = serde_json::from_str::<String>(b).map_err(|e| e.to_string())?;
        if op == "+" {
            if x.len() + y.len() > MAX_INPUT {
                return Err("String output exceeds limit".into());
            }
            return json_string(&(x + &y));
        }
        if let Some(v) = compare(op, x.cmp(&y)) {
            return Ok(v.to_string());
        }
        return Err("Unsupported string operator".into());
    }
    if a == "null" && b == "null" {
        return match op {
            "==" => Ok("true".into()),
            "!=" => Ok("false".into()),
            _ => Err("Unsupported null operator".into()),
        };
    }
    let (x, s) = numeric(a)?;
    let (y, t) = numeric(b)?;
    let lo = s.min(t);
    if let Some(v) = compare(op, (&x * ten(s - lo)).cmp(&(&y * ten(t - lo)))) {
        return Ok(v.to_string());
    }
    match op {
        "+" => number(x * ten(s - lo) + y * ten(t - lo), lo),
        "-" => number(x * ten(s - lo) - y * ten(t - lo), lo),
        "*" => number(x * y, s + t),
        "/" | "//" | "%" => {
            if y == BigInt::default() {
                return Err("Division by zero".into());
            }
            let (n, d) = (x * ten(s - lo), y * ten(t - lo));
            if op == "%" || op == "//" {
                let mut q = &n / &d;
                if &n % &d != BigInt::default() && n.sign() != d.sign() {
                    q -= 1;
                }
                return if op == "//" {
                    number(q, 0)
                } else {
                    number(n - q * d, lo)
                };
            }
            // Exact finite decimal only. No approximated nonterminating quotient.
            let mut n = n;
            for scale in 0..=NUM_LIMIT {
                if &n % &d == BigInt::default() {
                    return number(n / d, -(scale as i64));
                }
                n *= 10u32;
            }
            Err("Division has no exact decimal within 256 places".into())
        }
        "**" => {
            let exp = number(y, t)?
                .parse::<u32>()
                .map_err(|_| "Exponent must be an integer from 0 to 64")?;
            if exp > 64 || (x.to_str_radix(10).len().saturating_mul(exp as usize) > NUM_LIMIT * 2) {
                return Err("Exponent exceeds exact arithmetic limit".into());
            }
            number(x.pow(exp), s * exp as i64)
        }
        "&" | "|" | "^" => {
            let x = number(x, s)?
                .parse::<i64>()
                .map_err(|_| "Bitwise operands must be signed 64-bit integers")?;
            let y = number(y, t)?
                .parse::<i64>()
                .map_err(|_| "Bitwise operands must be signed 64-bit integers")?;
            Ok(match op {
                "&" => x & y,
                "|" => x | y,
                _ => x ^ y,
            }
            .to_string())
        }
        _ => Err("Unsupported binary operator".into()),
    }
}
fn compare(op: &str, c: Ordering) -> Option<bool> {
    Some(match op {
        "==" => c == Ordering::Equal,
        "!=" => c != Ordering::Equal,
        "<" => c == Ordering::Less,
        ">" => c == Ordering::Greater,
        "<=" => c != Ordering::Greater,
        ">=" => c != Ordering::Less,
        _ => return None,
    })
}

fn allowed_function(name: &str) -> bool {
    matches!(
        name,
        "len"
            | "keys"
            | "items"
            | "min"
            | "max"
            | "sum"
            | "enumerate"
            | "flatten"
            | "group_by"
            | "sort_by"
            | "min_by"
            | "max_by"
            | "sorted"
    )
}
fn literal_selector(e: &Expr) -> bool {
    match e {
        Expr::Literal(_) => true,
        Expr::Array(xs) => xs.iter().all(literal_selector),
        Expr::Unary("-", x) => matches!(x.as_ref(), Expr::Literal(_)),
        _ => false,
    }
}
// Recognize only a complete legacy function call with a singular source
// reference as its first argument. Direct-call errors are terminal, not
// retried via the AST (which would reset the costly aggregate budget).
fn direct_legacy_call(input: &str) -> bool {
    let Some((name, body)) = input.trim().split_once('(') else {
        return false;
    };
    let Some(body) = body.strip_suffix(')') else {
        return false;
    };
    if !allowed_function(name.trim()) {
        return false;
    }
    let mut quote = None;
    let mut escaped = false;
    let mut depth = 0usize;
    let mut end = body.len();
    for (i, c) in body.char_indices() {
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
            '"' | '`' => quote = Some(c),
            '(' | ')' => return false,
            '[' => depth += 1,
            ']' => {
                let Some(n) = depth.checked_sub(1) else {
                    return false;
                };
                depth = n;
            }
            ',' if depth == 0 && end == body.len() => end = i,
            _ => {}
        }
    }
    quote.is_none() && depth == 0 && singular_query(body[..end].trim()).is_ok()
}
fn tree_cost(nodes: &[Node]) -> usize {
    nodes.iter().fold(0usize, |n, x| {
        n.saturating_add(x.path.len())
            .saturating_add(x.label.len())
            .saturating_add(1)
    })
}
struct Eval<'a> {
    source: &'a str,
    nodes: &'a [Node],
    work: usize,
    paths: usize,
    aggregate_work: usize,
}
impl Eval<'_> {
    fn charge(&mut self, n: usize) -> Result<()> {
        self.work = self.work.saturating_add(n);
        if self.work > WORK {
            Err("Expression cumulative output/work exceeds 4 MiB".into())
        } else {
            Ok(())
        }
    }
    fn eval(&mut self, e: &Expr, depth: usize) -> Result<String> {
        if depth > DEPTH {
            return Err("Expression evaluation exceeds depth limit".into());
        }
        let next = depth + 1;
        let out = match e {
            Expr::Literal(s) => s.clone(),
            Expr::Path(p) => {
                self.charge(self.source.len().saturating_add(tree_cost(self.nodes)))?;
                self.paths = self.paths.saturating_add(self.nodes.len());
                if self.paths > 250_000 {
                    return Err("Expression path work exceeds limit".into());
                }
                let found = query_nodes(self.source, self.nodes, p)?;
                let [i] = found.as_slice() else {
                    return Err(
                        "Expression path must identify one existing node (missing or duplicate)"
                            .into(),
                    );
                };
                // A duplicate ancestor remains ambiguous even if only one
                // duplicate branch contains the final selected member.
                let mut at = *i;
                while let Some(parent) = self.nodes[at].parent {
                    if parent >= at {
                        return Err("Invalid source tree".into());
                    }
                    let candidate = &self.nodes[at].path;
                    let mut count = 0;
                    for sibling in self.nodes.iter().filter(|n| n.parent == Some(parent)) {
                        self.charge(
                            candidate
                                .len()
                                .saturating_add(sibling.path.len())
                                .saturating_add(1),
                        )?;
                        if sibling.path == *candidate {
                            count += 1;
                        }
                    }
                    self.paths = self.paths.saturating_add(self.nodes.len());
                    if self.paths > 250_000 || count != 1 {
                        return Err(
                            "Expression path is ambiguous or exceeds path work limit".into()
                        );
                    }
                    at = parent;
                }
                self.source
                    .get(self.nodes[*i].range.clone())
                    .ok_or("Invalid source range")?
                    .to_owned()
            }
            Expr::Array(xs) => {
                let v = xs
                    .iter()
                    .map(|x| self.eval(x, next))
                    .collect::<Result<Vec<_>>>()?;
                join(v.into_iter(), "[", "]")?
            }
            Expr::Object(xs) => {
                let mut v = Vec::new();
                for (k, x) in xs {
                    v.push(format!("{}:{}", json_string(k)?, self.eval(x, next)?));
                }
                join(v.into_iter(), "{", "}")?
            }
            Expr::Unary(op, x) => {
                let v = self.eval(x, next)?;
                if *op == "not" {
                    (!truth(&v)?).to_string()
                } else {
                    let (n, s) = numeric(v.trim())?;
                    number(if *op == "-" { -n } else { n }, s)?
                }
            }
            Expr::Binary(op, a, b) => {
                let a = self.eval(a, next)?;
                let b = self.eval(b, next)?;
                binary(op, &a, &b)?
            }
            Expr::Call(name, args) => {
                if !allowed_function(name) {
                    return Err("Unknown or unsupported read-only function".into());
                }
                if args.iter().skip(1).any(|arg| !literal_selector(arg)) {
                    return Err(
                        "Additional aggregate arguments must be literal selectors/options".into(),
                    );
                }
                if args.is_empty() || args.len() > 4 {
                    return Err("Function requires one to four arguments".into());
                }
                let raw = self.eval(&args[0], next)?;
                let nodes = tree(&raw)?;
                self.charge(tree_cost(&nodes))?;
                self.paths = self.paths.saturating_add(nodes.len());
                if self.paths > 250_000 {
                    return Err("Expression aggregate work exceeds limit".into());
                }
                let mut call = format!("{name}(@");
                for arg in &args[1..] {
                    let v = self.eval(arg, next)?;
                    call.push(',');
                    call.push_str(&v);
                }
                call.push(')');
                legacy_result(&raw, &nodes, &call, &mut self.aggregate_work)?
                    .ok_or("Unsupported function")?
            }
        };
        if out.len() > MAX_INPUT {
            return Err("Expression output exceeds 1 MiB".into());
        }
        self.charge(out.len().saturating_add(1))?;
        Ok(out)
    }
}

/// Evaluate one read-only expression against a validated source tree. A result
/// is standalone JSON; never a source location or authorization to write.
pub fn expression_result_json(source: &str, nodes: &[Node], expr: &str) -> Result<String> {
    if expr.len() > 4096 || source.len() > MAX_INPUT || nodes.len() > MAX_NODES {
        return Err("Expression/source budget exceeded".into());
    }
    if direct_legacy_call(expr) {
        return legacy_result(source, nodes, expr, &mut { AGGREGATE_WORK })?
            .ok_or("Unsupported function".into());
    }
    let mut p = Parser {
        s: expr,
        pos: 0,
        count: 0,
    };
    let ast = p.expr(0, 0)?;
    p.ws();
    if !p.rest().is_empty() {
        return Err(format!("Unsupported expression suffix at byte {}", p.pos));
    }
    let out = Eval {
        source,
        nodes,
        work: 0,
        paths: 0,
        aggregate_work: AGGREGATE_WORK,
    }
    .eval(&ast, 0)?;
    tree(&out)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn run(s: &str, q: &str) -> Result<String> {
        expression_result_json(s, &tree(s)?, q)
    }
    #[test]
    fn composition() {
        assert_eq!(
            run(r#"{"x":9007199254740993,"y":[1,2]}"#, "`sum` + `mary`").unwrap(),
            r#""summary""#
        );
        assert_eq!(run(r#"{"x":9007199254740993,"y":[1,2]}"#,r#"{"total": @.x + sum(@.y), "values":[2 ** 3 ** 2,-2 ** 2, 3 / 8, true & false, not null]}"#).unwrap(),r#"{"total":9007199254740996,"values":[512,-4,0.375,false,true]}"#);
        assert_eq!(run("{}", r#"sum(j`[0.1,0.2]`) == 0.3"#).unwrap(), "true");
        assert_eq!(run("{}", r#"len(flatten([[1,2],3]))"#).unwrap(), "3");
        assert_eq!(run("{}", r#"-7 // 3"#).unwrap(), "-3");
        assert_eq!(run("{}", r#"-7 % 3"#).unwrap(), "2");
        assert_eq!(
            run(r#"{"dup":1,"dup":2}"#, r#"items(@)"#).unwrap(),
            r#"[["dup",1],["dup",2]]"#
        );
    }
    #[test]
    fn computed_dispatch_preserves_source_and_legacy() {
        let source = r#"{"a":2,"arr":[9007199254740993,-0.00],"d":1,"d":2}"#;
        let nodes = tree(source).unwrap();
        let call = |q| super::super::query_result_json(source, &nodes, q);
        assert_eq!(call("@.a").unwrap(), None);
        assert_eq!(call("@.*").unwrap(), None);
        assert_eq!(call("@.missing").unwrap(), None);
        assert_eq!(call("@.a + 1").unwrap(), Some("3".into()));
        assert_eq!(
            call("enumerate(@.arr)").unwrap(),
            Some("[[0,9007199254740993],[1,-0.00]]".into())
        );
        assert_eq!(call("len(enumerate(@.arr))").unwrap(), Some("2".into()));
        assert!(call("@.d + 1").is_err());
        assert!(call("sum(@.arr) = 0").is_err());
    }
    #[test]
    fn aggregate_budget_and_legacy_errors_are_terminal() {
        assert!(direct_legacy_call("sorted(@,true)"));
        assert!(direct_legacy_call("group_by(@,`group, (quoted)`)"));
        assert!(!direct_legacy_call("sum(@) + (1)"));
        assert!(!direct_legacy_call("len(sorted(@))"));
        assert!(!direct_legacy_call("sum(@[:])"));
        let src = format!("[\"{}\",{}\"x\"]", "a".repeat(14_000), "\"x\",".repeat(48));
        let oversized = format!("[\"{}\",{}\"x\"]", "a".repeat(700_000), "\"x\",".repeat(32));
        let expected = legacy_result(&oversized, &tree(&oversized).unwrap(), "sorted(@)", &mut {
            AGGREGATE_WORK
        })
        .unwrap_err();
        assert_eq!(run(&oversized, "sorted(@)").unwrap_err(), expected);
        let direct = run(&src, "sorted(@)").unwrap();
        assert!(!direct.is_empty());
        assert!(run(&src, "[len(sorted(@)),len(sorted(@)),len(sorted(@))]")
            .unwrap_err()
            .contains("work limit"));
        assert!(run(r#"{"a":{"rows":[]},"a":{}}"#, "len(@.a.rows)")
            .unwrap_err()
            .contains("duplicate ancestor"));
        assert!(run(r#"{"a":{"rows":[]},"a":{}}"#, "len(@.a.rows) + 1").is_err());
        assert!(run("[1]", "sum(@[:])").is_err());
        assert_eq!(run("[1]", "sum(@) + (2)").unwrap(), "3");
    }
    #[test]
    fn rejects() {
        for q in [
            "@.dup",
            "@.missing",
            "1/0",
            "1/3",
            "1e500 + 1",
            "2 ** 10000000",
            "exec(@)",
            "@ = 2",
            "1;2",
            "1 || 2",
            "[1,]",
            "NaN",
            "1 + {}",
            "sum(@) = 4",
        ] {
            assert!(run(r#"{"dup":1,"dup":2}"#, q).is_err(), "{q}");
        }
        assert!(run("{}", &format!("{}1{}", "(".repeat(60), ")".repeat(60))).is_err());
        assert!(run("{}", &"1+".repeat(300)).is_err());
    }
}
