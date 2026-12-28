// SPDX-License-Identifier: MIT
use notepadcp_core::{Document, Movement};
use unicode_segmentation::UnicodeSegmentation;
fn reference(s: &str) -> Vec<usize> {
    let mut out = vec![0];
    let b = s.as_bytes();
    let mut n = 0;
    while n < b.len() {
        if b[n] == b'\r' && b.get(n + 1) == Some(&b'\n') {
            n += 2;
            out.push(n);
        } else if matches!(b[n], b'\r' | b'\n') {
            n += 1;
            out.push(n);
        } else {
            n += 1;
        }
    }
    out
}
fn verify(d: &Document) {
    let r = reference(d.text());
    assert_eq!(d.line_count(), r.len());
    let mut max = 0;
    for (i, &start) in r.iter().enumerate() {
        let end = r.get(i + 1).copied().unwrap_or(d.text().len());
        max = max.max(end - start);
        assert_eq!(d.line_start(i), start);
        assert_eq!(d.line_index(start), i);
        if end > start {
            assert_eq!(d.line_index(end - 1), i);
        }
    }
    assert_eq!(d.line_start(r.len()), d.text().len());
    assert_eq!(d.longest_line_span(), max);
}
#[test]
fn block_index_matches_full_reference_after_mixed_eol_edits_undo_and_redo() {
    let mut d = Document::from_text("字🙂\r\n012\r\nA\rB\n".repeat(1800));
    verify(&d);
    let mut rand = 0x12345678u64;
    for k in 0..600 {
        rand = rand.wrapping_mul(6364136223846793005).wrapping_add(1);
        let a = d.view_position((rand >> 32) as usize % (d.text().len() + 1));
        let end = d.view_position((a + (rand % 80) as usize).min(d.text().len()));
        let insert = ["", "🧪", "ab\r", "\nx", "\r\n", "字\n"][k % 6];
        d.replace_range(a..end, insert).unwrap();
        verify(&d);
        if k % 5 == 0 && d.undo() {
            verify(&d);
            assert!(d.redo());
            verify(&d);
        }
    }
}
#[test]
fn word_navigation_has_unchanged_unicode_and_eol_semantics() {
    let text = "hello can't 3.7\n\n中文_文字👩‍🚀  !!\r\nfoo.bar e\u{301} 🇨🇳\rletters\r\n\u{0600}a";
    let mut d = Document::from_text(text);
    let words: Vec<_> = text
        .split_word_bound_indices()
        .filter(|(_, s)| s.chars().any(|c| c.is_alphanumeric() || c == '_'))
        .map(|(i, _)| i)
        .collect();
    for p in text.char_indices().map(|(p, _)| p).chain([text.len()]) {
        for (m, expected) in [
            (
                Movement::WordLeft,
                words.iter().rev().find(|&&v| v < p).copied().unwrap_or(0),
            ),
            (
                Movement::WordRight,
                words
                    .iter()
                    .find(|&&v| v > p)
                    .copied()
                    .unwrap_or(text.len()),
            ),
            (
                Movement::Left,
                text.grapheme_indices(true)
                    .rev()
                    .find(|(v, _)| *v < p)
                    .map_or(0, |(v, _)| v),
            ),
            (
                Movement::Right,
                text.grapheme_indices(true)
                    .find(|(v, _)| *v > p)
                    .map_or(text.len(), |(v, _)| v),
            ),
        ] {
            d.set_selection(p, p).unwrap();
            d.move_cursor(m, false);
            assert_eq!(d.cursor(), expected, "at UTF-8 position {p}");
        }
    }
}
#[test]
fn selected_scalar_count_handles_overlaps_reversed_and_changed_content() {
    let mut d = Document::from_text("甲👩‍🚀abcdefé");
    let offsets: Vec<_> = d
        .text()
        .char_indices()
        .map(|(i, _)| i)
        .chain([d.text().len()])
        .collect();
    for &a in &offsets {
        for &b in &offsets {
            d.set_selection(a, b).unwrap();
            assert_eq!(d.selected_char_count(), d.selected_text().chars().count());
        }
    }
    d.replace_range(0..3, "z").unwrap();
    d.set_selection(d.text().len(), 0).unwrap();
    assert_eq!(d.selected_char_count(), d.selected_text().chars().count());
    assert!(d.undo());
    d.set_selection(0, d.text().len()).unwrap();
    assert_eq!(d.selected_char_count(), d.selected_text().chars().count());
}
