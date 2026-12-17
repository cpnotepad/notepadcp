use notepadcp_core::{decode, encode, CoreError, Document, Encoding, Eol, Movement, SearchOptions};

#[test]
fn unicode_boundaries_and_motion() {
    let mut d = Document::from_text("a👩‍💻e\u{301}\r\n乙");
    assert_eq!(d.line_count(), 2);
    assert_eq!(d.line(0), "a👩‍💻e\u{301}");
    assert!(d.set_selection(2, 2).is_err());
    d.move_cursor(Movement::Right, false);
    d.move_cursor(Movement::Right, true);
    assert_eq!(d.selected_text(), "👩‍💻");
    d.backspace();
    assert_eq!(d.text(), "ae\u{301}\r\n乙");
    d.move_cursor(Movement::Right, false);
    d.delete_forward();
    assert_eq!(d.text(), "ae\u{301}乙");
    d.undo();
    d.undo();
    assert_eq!(d.selected_text(), "👩‍💻");
    assert!(!d.is_dirty());
}
#[test]
fn records_edits_with_saved_branch_identity() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("doc.txt");
    let mut d = Document::new();
    d.insert("one");
    d.save_as(&file).unwrap();
    assert!(!d.is_dirty());
    d.insert(" two");
    assert!(d.is_dirty());
    assert!(d.undo());
    assert!(!d.is_dirty());
    assert!(d.redo());
    assert!(d.is_dirty());
    assert!(d.undo());
    assert!(d.undo());
    assert!(d.is_dirty());
    d.insert("new branch");
    assert!(!d.redo());
    assert!(d.is_dirty());
}
#[test]
fn longest_column_survives_short_lines() {
    let mut d = Document::from_text("abcde\n中\n01234");
    d.jump(0, 4, false);
    d.move_cursor(Movement::Down, false);
    assert_eq!(d.cursor(), 9);
    d.move_cursor(Movement::Down, false);
    assert_eq!(&d.text()[d.cursor()..], "4");
}
#[test]
fn indentation_newline_and_overwrite() {
    let mut d = Document::from_text("\tx界\r\n");
    d.jump(0, 1, false);
    d.set_overwrite(true);
    d.insert("✅");
    assert_eq!(d.text(), "\t✅界\r\n");
    d.newline();
    assert_eq!(d.text(), "\t✅\r\n\t界\r\n");
    d.set_insert_spaces(true);
    d.set_tab_width(2);
    d.indent();
    assert_eq!(d.line(1), "\t  界");
    d.unindent();
    assert_eq!(d.line(1), "  界");
}
#[test]
fn line_edits_preserve_mixed_endings_and_bookmarks() {
    let mut d = Document::from_text("b\r\na\nc\r");
    d.toggle_bookmark(0);
    d.move_lines(false);
    assert_eq!(d.text(), "a\r\nb\nc\r");
    assert_eq!(d.next_bookmark(false), Some(1));
    d.jump(1, 0, false);
    d.duplicate_lines();
    assert_eq!(d.text(), "a\r\nb\nb\nc\r");
    assert_eq!(d.line_index(d.cursor()), 2);
    d.delete_lines();
    assert_eq!(d.text(), "a\r\nb\nc\r");
    d.sort_lines(true);
    assert_eq!(d.text(), "c\r\nb\na\r");
    d.set_eol(Eol::Lf);
    assert_eq!(d.text(), "c\nb\na\n");
    d.undo();
    assert_eq!(d.text(), "c\r\nb\na\r");
}
#[test]
fn duplicate_last_line_without_spurious_newline() {
    let mut d = Document::from_text("a\nbeta");
    d.jump(1, 2, false);
    d.duplicate_lines();
    assert_eq!(d.text(), "a\nbeta\nbeta");
    assert_eq!(d.line_index(d.cursor()), 2);
    assert_eq!(d.cursor() - d.line_start(2), 2);
}
#[test]
fn unicode_search_regex_and_no_infinite_zero_width() {
    let mut d = Document::from_text("é É aé\r\nabc-123\r\nabc-456");
    let whole = SearchOptions {
        whole_word: true,
        ..Default::default()
    };
    assert_eq!(d.find_all("é", whole).unwrap().len(), 2);
    assert_eq!(
        d.find_all(
            "é",
            SearchOptions {
                case_sensitive: true,
                ..whole
            }
        )
        .unwrap()
        .len(),
        1
    );
    let rx = SearchOptions {
        regex: true,
        wrap: false,
        ..Default::default()
    };
    let r = d.find("^", rx, false).unwrap().unwrap();
    assert_eq!(r, 0..0);
    d.set_selection(r.start, r.end).unwrap();
    assert_eq!(d.find("^", rx, false).unwrap(), Some(11..11));
    assert_eq!(d.replace_all(r"abc-(\d+)", "$1", rx).unwrap(), 2);
    assert_eq!(d.text(), "é É aé\r\n123\r\n456");
    assert!(d.undo());
    assert_eq!(d.replace_all("^", "!", rx).unwrap(), 3);
    assert_eq!(d.text(), "!é É aé\r\n!abc-123\r\n!abc-456");
    assert!(d.find_all("[", rx).is_err());
}
#[test]
fn never_silently_loses_encoding_data() {
    for (e, s) in [
        (Encoding::Utf8, "👩‍💻"),
        (Encoding::Utf8Bom, "😀"),
        (Encoding::Utf16Le, "正文😀"),
        (Encoding::Utf16Be, "繁體😀"),
        (Encoding::Windows1252, "€é"),
        (Encoding::Gbk, "汉字"),
        (Encoding::Big5, "繁體"),
        (Encoding::ShiftJis, "日本語"),
    ] {
        let bytes = encode(s, e).unwrap();
        assert_eq!(decode(&bytes, Some(e)).unwrap(), (s.into(), e));
    }
    assert!(encode("😀", Encoding::Windows1252).is_err());
    assert!(decode(&[255, 254, 128], None).is_err());
}
#[test]
fn conflict_and_recovery_are_nondestructive() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("original.txt");
    let recovery = folder.path().join("recover.txt");
    let original = b"\xef\xbb\xbfa\r\nb\nc\r";
    std::fs::write(&file, original).unwrap();
    let mut d = Document::open(&file).unwrap();
    d.save().unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), original);
    d.insert("x");
    std::fs::write(&file, "external").unwrap();
    assert!(matches!(d.save(), Err(CoreError::FileConflict(_))));
    assert!(matches!(d.save_as(&file), Err(CoreError::FileConflict(_))));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "external");
    d.save_recovery_copy(&recovery).unwrap();
    assert_eq!(std::fs::read_to_string(&recovery).unwrap(), d.text());
    assert!(d.save_recovery_copy(&recovery).is_err());
    assert!(d.is_dirty());
}

#[test]
fn incremental_line_index_matches_full_rebuild_at_every_boundary() {
    for &src in &[
        "",
        "abc\nx\r𐌀\r\n\r\n",
        "\r\r\n\n\n",
        "a\nb\rc\r\nd\ne\nf\ng",
    ] {
        for start in (0..=src.len()).filter(|&i| src.is_char_boundary(i)) {
            for end in (start..=src.len()).filter(|&i| src.is_char_boundary(i)) {
                for replacement in ["", "a", "\n", "\r", "\r\n", "🙌\r\n\r九\r"] {
                    let mut d = Document::from_text(src);
                    d.replace_range(start..end, replacement).unwrap();
                    let expected = Document::from_text(d.text());
                    assert_eq!(
                        d.line_count(),
                        expected.line_count(),
                        "{src:?}, {start}..{end}, {replacement:?}"
                    );
                    for i in 0..=d.line_count() {
                        assert_eq!(d.line_start(i), expected.line_start(i));
                        assert_eq!(d.line(i), expected.line(i));
                    }
                    if d.undo() {
                        assert_eq!(d.text(), src);
                    }
                }
            }
        }
    }
}
#[test]
fn reordered_empty_row_does_not_merge_mixed_endings() {
    let mut d = Document::from_text("a\rb\n\nc");
    d.jump(2, 0, false);
    d.move_lines(true);
    assert_eq!(d.line_count(), 4);
    assert_eq!(d.line(1), "");
    assert_eq!(d.line(2), "b");
    assert_eq!(d.text(), "a\r\r\nb\nc");
}

#[test]
fn recovered_draft_has_no_live_path_and_overwrite_is_explicit() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("draft.txt");
    std::fs::write(&file, "external").unwrap();
    let mut d = Document::restore(
        Some(file.clone()),
        "recovered".into(),
        Encoding::Utf8,
        Eol::CrLf,
    )
    .unwrap();
    assert_eq!(d.path(), None);
    assert_eq!(d.recovery_source(), Some(file.as_path()));
    assert!(d.is_dirty());
    assert!(matches!(d.save(), Err(CoreError::NoPath)));
    assert!(d.save_as(&file).is_err());
    d.save_as_overwrite(&file).unwrap();
    assert_eq!(d.recovery_source(), None);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "recovered");
    let revision = d.revision();
    d.insert("!");
    assert_ne!(d.revision(), revision);
    d.undo();
    assert_eq!(d.revision(), revision);
    std::fs::write(&file, "external again").unwrap();
    assert!(matches!(
        d.save_as_overwrite(&file),
        Err(CoreError::FileConflict(_))
    ));
}

#[test]
fn saved_copy_binds_approved_identity_and_leaves_document_history_untouched() {
    use notepadcp_core::CopyOverwrite;
    let dir = tempfile::tempdir().unwrap();
    let original = dir.path().join("original.txt");
    let target = dir.path().join("copy.txt");
    std::fs::write(&original, b"\xef\xbb\xbfA\r\n").unwrap();
    std::fs::write(&target, b"target").unwrap();
    let doc = Document::open(&original).unwrap();
    assert!(doc.save_copy(&target, None).is_err());
    let approved = CopyOverwrite::inspect(&target).unwrap();
    let prior = dir.path().join("different-inode.txt");
    std::fs::rename(&target, &prior).unwrap();
    std::fs::write(&target, b"target").unwrap();
    assert!(doc.save_copy(&target, Some(&approved)).is_err());
    assert_eq!(std::fs::read(&target).unwrap(), b"target");
    let approved = CopyOverwrite::inspect(&target).unwrap();
    doc.save_copy(&target, Some(&approved)).unwrap();
    assert_eq!(std::fs::read(&target).unwrap(), b"\xef\xbb\xbfA\r\n");
    assert!(doc.save_copy(&original, None).is_err());
    assert_eq!(doc.path(), original.canonicalize().ok().as_deref());
    assert!(!doc.is_dirty());
}

#[test]
#[cfg(unix)]
fn save_copy_and_rename_never_write_through_symbolic_links() {
    use std::{fs, os::unix::fs::symlink};
    let dir = tempfile::tempdir().unwrap();
    let original = dir.path().join("original.txt");
    let alias = dir.path().join("alias.txt");
    let other = dir.path().join("other.txt");
    fs::write(&original, b"original").unwrap();
    fs::write(&other, b"other").unwrap();
    symlink(&original, &alias).unwrap();
    let mut doc = Document::open(&original).unwrap();
    assert!(doc.save_copy(&alias, None).is_err());
    assert!(doc.rename_file(&alias).is_err());
    assert!(fs::symlink_metadata(&alias).unwrap().is_symlink());
    fs::remove_file(&original).unwrap();
    symlink(&other, &original).unwrap();
    let target = dir.path().join("new.txt");
    assert!(doc.rename_file(&target).is_err());
    assert!(!target.exists());
    assert!(fs::symlink_metadata(&original).unwrap().is_symlink());
    assert_eq!(fs::read(&other).unwrap(), b"other");
}

#[test]
#[cfg(any(
    windows,
    target_os = "linux",
    target_os = "android",
    target_vendor = "apple"
))]
fn rename_refuses_replacement_source_even_if_the_bytes_match() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.txt");
    let old = dir.path().join("original-object.txt");
    let target = dir.path().join("target.txt");
    std::fs::write(&source, b"unchanged bytes").unwrap();
    let mut doc = Document::open(&source).unwrap();
    std::fs::rename(&source, &old).unwrap();
    std::fs::write(&source, b"unchanged bytes").unwrap();
    assert!(doc.rename_file(&target).is_err());
    assert!(!target.exists());
    assert_eq!(std::fs::read(&source).unwrap(), b"unchanged bytes");
    assert_eq!(doc.path(), source.canonicalize().ok().as_deref());
}

#[test]
#[cfg(windows)]
fn rename_respects_windows_share_locks() {
    use std::{fs::OpenOptions, os::windows::fs::OpenOptionsExt};
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.txt");
    let target = dir.path().join("target.txt");
    std::fs::write(&source, b"locked bytes").unwrap();
    let mut doc = Document::open(&source).unwrap();
    // Other readers can hash this file but a rename requires delete sharing.
    let fd = OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&source)
        .unwrap();
    assert!(doc.rename_file(&target).is_err());
    assert!(!target.exists());
    assert_eq!(std::fs::read(&source).unwrap(), b"locked bytes");
    drop(fd);
    doc.rename_file(&target).unwrap();
    assert!(!source.exists() && target.is_file());
}

#[test]
fn tab_spaces_align_on_visual_grapheme_columns_without_rewriting_text() {
    let mut doc = Document::from_text("汉e\u{301}👩‍💻");
    doc.set_tab_width(4);
    doc.set_insert_spaces(true);
    let end = doc.text().len();
    doc.set_selection(end, end).unwrap();
    doc.indent();
    // Display columns: CJK 2, combining sequence 1, ZWJ emoji 2; 5 -> 8.
    assert_eq!(doc.text(), "汉e\u{301}👩‍💻   ");
    assert!(doc.undo());
    assert_eq!(doc.text(), "汉e\u{301}👩‍💻");
}

#[test]
fn insertion_relative_caret_is_validated_and_restored_by_redo() {
    let mut doc = Document::from_text("ab");
    doc.set_selection(2, 2).unwrap();
    assert!(doc.replace_range_with_caret(2..2, "「」", 1).is_err());
    assert_eq!(doc.text(), "ab");
    assert!(!doc.can_undo());
    doc.replace_range_with_caret(2..2, "「」", "「".len())
        .unwrap();
    assert_eq!((doc.text(), doc.cursor()), ("ab「」", "ab「".len()));
    assert!(doc.undo());
    assert_eq!((doc.text(), doc.cursor()), ("ab", 2));
    assert!(doc.redo());
    assert_eq!((doc.text(), doc.cursor()), ("ab「」", "ab「".len()));
}
