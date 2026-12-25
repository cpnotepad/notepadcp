// SPDX-License-Identifier: MIT
//! Prevent declarative command menus and the public compatibility matrix from drifting.
//! Listing an ID is not functional proof: the matrix separately records test coverage.
use regex::Regex;
use serde_json::Value;
use std::collections::BTreeSet;
#[test]
fn every_declared_first_party_command_is_documented_and_no_placeholder_is_listed() {
    let matrix = include_str!("../../../official-plugins/upstream-command-matrix.md");
    for (alias, expected, manifest) in [
        (
            "J",
            "cpnotepad-json-tools",
            include_str!("../../../official-plugins/packages/cpnotepad-json-tools.json"),
        ),
        (
            "M",
            "cpnotepad-mime-tools",
            include_str!("../bundled/cpnotepad-mime-tools.json"),
        ),
        (
            "C",
            "cpnotepad-converter",
            include_str!("../bundled/cpnotepad-converter.json"),
        ),
        (
            "E",
            "cpnotepad-export-tools",
            include_str!("../bundled/cpnotepad-export-tools.json"),
        ),
    ] {
        let meta: Value = serde_json::from_str(manifest).unwrap();
        assert_eq!(meta["id"], expected);
        let prefix = format!("{expected}.");
        let declarations: BTreeSet<_> = meta["commands"]
            .as_array()
            .unwrap()
            .iter()
            .map(|spec| {
                spec["id"]
                    .as_str()
                    .unwrap()
                    .strip_prefix(&prefix)
                    .unwrap()
                    .to_owned()
            })
            .collect();
        let words = Regex::new(&format!(r"\b{alias}\.([a-z][a-z0-9-]*)")).unwrap();
        let documented: BTreeSet<_> = words
            .captures_iter(matrix)
            .map(|c| c[1].to_owned())
            .collect();
        assert_eq!(
            declarations, documented,
            "matrix and package disagree on {expected}"
        );
    }
}
