use crate::{CoreError, Document};
use regex::{Captures, Regex, RegexBuilder};
use std::{ops::Range, sync::OnceLock};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SearchOptions {
    pub regex: bool,
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub wrap: bool,
}
impl Default for SearchOptions {
    fn default() -> Self {
        Self {
            regex: false,
            case_sensitive: false,
            whole_word: false,
            wrap: true,
        }
    }
}

fn matcher(pattern: &str, opt: SearchOptions) -> Result<Regex, CoreError> {
    let escaped;
    let p = if opt.regex {
        pattern
    } else {
        escaped = regex::escape(pattern);
        &escaped
    };
    Ok(RegexBuilder::new(p)
        .case_insensitive(!opt.case_sensitive)
        .multi_line(true)
        .crlf(true)
        .build()?)
}
fn word(c: char) -> bool {
    static WORD: OnceLock<Regex> = OnceLock::new();
    let mut bytes = [0; 4];
    WORD.get_or_init(|| Regex::new(r"^\w$").unwrap())
        .is_match(c.encode_utf8(&mut bytes))
}
fn accepted(text: &str, opt: SearchOptions, range: &Range<usize>) -> bool {
    !opt.whole_word
        || (!text[..range.start].chars().next_back().is_some_and(word)
            && !text[range.end..].chars().next().is_some_and(word))
}
impl Document {
    pub fn find_all(
        &self,
        pattern: &str,
        opt: SearchOptions,
    ) -> Result<Vec<Range<usize>>, CoreError> {
        if pattern.is_empty() {
            return Ok(vec![]);
        }
        Ok(matcher(pattern, opt)?
            .find_iter(self.text())
            .map(|m| m.range())
            .filter(|r| accepted(self.text(), opt, r))
            .collect())
    }
    pub fn find(
        &self,
        pattern: &str,
        opt: SearchOptions,
        backwards: bool,
    ) -> Result<Option<Range<usize>>, CoreError> {
        if pattern.is_empty() {
            return Ok(None);
        }
        let re = matcher(pattern, opt)?;
        let text = self.text();
        let sel = self.selection();
        let last = self.last_empty_find.borrow();
        let excluded = last
            .as_ref()
            .filter(|(p, o, b, i)| {
                sel.is_empty() && *i == sel.start && p == pattern && *o == opt && *b == backwards
            })
            .map(|(_, _, _, i)| *i);
        drop(last);
        // Keep constant match storage. Iterating the original haystack preserves
        // global non-overlap, anchors and zero-width behavior even at the caret.
        let mut wrap_candidate = None;
        let mut found = None;
        for m in re.find_iter(text) {
            let r = m.range();
            if (r.is_empty() && Some(r.start) == excluded) || !accepted(text, opt, &r) {
                continue;
            }
            if backwards {
                if r.end <= sel.start {
                    found = Some(r.clone());
                } else if found.is_some() || !opt.wrap {
                    break;
                }
                if opt.wrap {
                    wrap_candidate = Some(r);
                }
            } else if r.start >= sel.end {
                found = Some(r);
                break;
            } else if opt.wrap && wrap_candidate.is_none() {
                wrap_candidate = Some(r);
            }
        }
        let found = found.or(wrap_candidate);
        *self.last_empty_find.borrow_mut() = found
            .as_ref()
            .filter(|r| r.is_empty())
            .map(|r| (pattern.into(), opt, backwards, r.start));
        Ok(found)
    }

    pub fn replace_next(
        &mut self,
        pattern: &str,
        replacement: &str,
        opt: SearchOptions,
        backwards: bool,
    ) -> Result<Option<Range<usize>>, CoreError> {
        if pattern.is_empty() {
            return Ok(None);
        }
        let re = matcher(pattern, opt)?;
        let sel = self.selection();
        let current = (!sel.is_empty()
            || self
                .last_empty_find
                .borrow()
                .as_ref()
                .is_some_and(|(p, o, b, i)| {
                    p == pattern && *o == opt && *b == backwards && *i == sel.start
                }))
        .then(|| re.captures_at(self.text(), sel.start))
        .flatten()
        .filter(|c| c.get(0).is_some_and(|m| m.range() == sel) && accepted(self.text(), opt, &sel));
        let selected = if let Some(c) = current {
            Some((sel, expansion(&c, replacement, opt.regex)))
        } else if let Some(r) = self.find(pattern, opt, backwards)? {
            let s = re
                .captures_at(self.text(), r.start)
                .filter(|c| c.get(0).is_some_and(|m| m.range() == r))
                .map(|c| expansion(&c, replacement, opt.regex));
            s.map(|s| (r, s))
        } else {
            None
        };
        if let Some((r, s)) = selected {
            let result = r.start..r.start + s.len();
            let empty = r.is_empty();
            self.replace_range(r, &s)?;
            self.set_selection(
                if backwards { result.start } else { result.end },
                if backwards { result.start } else { result.end },
            )?;
            if empty {
                *self.last_empty_find.borrow_mut() =
                    Some((pattern.into(), opt, backwards, self.cursor()));
            }
            Ok(Some(result))
        } else {
            Ok(None)
        }
    }

    pub fn replace_all(
        &mut self,
        pattern: &str,
        replacement: &str,
        opt: SearchOptions,
    ) -> Result<usize, CoreError> {
        if pattern.is_empty() {
            return Ok(0);
        }
        let matcher = matcher(pattern, opt)?;
        let before = self.meta.clone();
        let mut out = String::with_capacity(self.text.len());
        let mut matches = Vec::new();
        let mut last = 0;
        for c in matcher.captures_iter(self.text()) {
            let m = c.get(0).unwrap();
            if !accepted(self.text(), opt, &m.range()) {
                continue;
            }
            out.push_str(&self.text[last..m.start()]);
            let new_start = out.len();
            if opt.regex {
                c.expand(replacement, &mut out);
            } else {
                out.push_str(replacement);
            }
            matches.push((m.range(), new_start..out.len()));
            last = m.end();
        }
        out.push_str(&self.text[last..]);
        let map = |p| {
            let idx = matches.partition_point(|(old, _)| old.start <= p);
            if idx == 0 {
                p
            } else {
                let (old, new) = &matches[idx - 1];
                if p < old.end {
                    new.start
                } else {
                    new.end + p - old.end
                }
            }
        };
        let caret = crate::Caret {
            anchor: map(self.anchor()),
            cursor: map(self.cursor()),
        };
        let old_marks: Vec<_> = self
            .bookmarks()
            .iter()
            .map(|&l| map(self.line_start(l)))
            .collect();
        if let Some(patch) = self.diff_apply(&out) {
            self.meta.caret = caret;
            self.meta.bookmarks = old_marks.into_iter().map(|p| self.line_index(p)).collect();
            self.record(before, Some(patch));
        }
        Ok(matches.len())
    }
}
fn expansion(c: &Captures<'_>, replacement: &str, regex: bool) -> String {
    if regex {
        let mut out = String::new();
        c.expand(replacement, &mut out);
        out
    } else {
        replacement.to_owned()
    }
}
