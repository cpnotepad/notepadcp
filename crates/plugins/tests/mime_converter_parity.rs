// SPDX-License-Identifier: MIT
//! Original behavioral fixtures derived from documented mode arguments and
//! protocol rules, not copied from upstream source/tests or executables.
use notepadcp_plugins::mime_converter::transform;
fn mime(id: &str, s: &str) -> Result<String, String> {
    transform(&format!("cpnotepad-mime-tools.{id}"), s)
}
fn cv(id: &str, s: &str) -> Result<String, String> {
    transform(&format!("cpnotepad-converter.{id}"), s)
}
#[test]
fn base64_encoding_mode_boundaries_and_line_separators() {
    for n in [0, 1, 2, 3, 47, 48, 49, 56, 57, 58, 64, 75, 76, 77, 96, 97] {
        let input = "A".repeat(n);
        let main = "QUFB".repeat(n / 3);
        let (tail, pad) = match n % 3 {
            0 => ("", ""),
            1 => ("QQ", "=="),
            _ => ("QUE", "="),
        };
        let no_pad = format!("{main}{tail}");
        let with_pad = format!("{no_pad}{pad}");
        let expected_unix = with_pad
            .as_bytes()
            .chunks(64)
            .map(|s| std::str::from_utf8(s).unwrap())
            .collect::<Vec<_>>()
            .join("\n");
        assert_eq!(mime("base64-encode", &input).unwrap(), no_pad, "n={n}");
        assert_eq!(
            mime("base64-encode-padding", &input).unwrap(),
            with_pad,
            "n={n}"
        );
        assert_eq!(
            mime("base64-encode-unix", &input).unwrap(),
            expected_unix,
            "n={n}"
        );
        assert!(!expected_unix.ends_with('\n') && !expected_unix.contains('\r'));
        assert_eq!(mime("base64-decode-strict", &expected_unix).unwrap(), input);
    }
    for (in_text, out_text) in [
        ("a\r\n\r\nb\rc\n", "YQ\r\n\r\nYg\rYw\n"),
        ("\r\n", "\r\n"),
        ("猫\n犬", "54yr\n54qs"),
    ] {
        assert_eq!(mime("base64-encode-line", in_text).unwrap(), out_text);
        assert_eq!(mime("base64-decode-line", out_text).unwrap(), in_text);
    }
}
#[test]
fn base64_decoder_valid_segments_and_fail_closed_cases() {
    // Strict accepts ordinary Base64 whitespace and a valid unpadded tail.
    for (input, expected) in [
        ("Zg", "f"),
        ("Zm8", "fo"),
        ("Q U\tF\rB\nQQ==", "AAAA"),
        ("Zg== \r\n", "f"),
    ] {
        assert_eq!(mime("base64-decode-strict", input).unwrap(), expected);
        assert_eq!(mime("base64-decode", input).unwrap(), expected);
    }
    // Delimiters are not silently deleted; the explicit reset mode also
    // preserves all four whitespace characters between independent runs.
    assert_eq!(
        mime("base64-decode", "Y2F0|ZG9n.77yB").unwrap(),
        "cat|dog.！"
    );
    assert_eq!(
        mime("base64-decode-line", "YQ== Yg\tYw==\r\nZA\n").unwrap(),
        "a b\tc\r\nd\n"
    );
    assert!(mime("base64-decode-strict", "Y2F0|ZG9n").is_err());
    for input in ["YQ=", "YQ===", "YR==", "YQ==Yg==", "A?", "/w=="] {
        assert!(mime("base64-decode", input).is_err(), "{input}");
        assert!(mime("base64-decode-strict", input).is_err(), "{input}");
    }
    // Unicode delimiters are preserved without interpreting their high-bit
    // bytes as ASCII alphabet characters.
    assert_eq!(mime("base64-decode", "YWJj·ZGVm").unwrap(), "abc·def");
}
#[test]
fn rfc1738_and_extended_and_full_ascii_tables_and_mixed_lines() {
    // Independently specified RFC 1738 printable safe punctuation, and the
    // documented Extended subset. RFC 1738 treats '~' as unsafe.
    let rfc_safe = "$-_.+!*'(),";
    let extended_safe = "-_.";
    for b in 0x20u8..=0x7e {
        let s = (b as char).to_string();
        for (mode, safe_punct) in [
            ("url-encode", rfc_safe),
            ("url-encode-extended", extended_safe),
        ] {
            let expected = if b.is_ascii_alphanumeric() || safe_punct.contains(b as char) {
                s.clone()
            } else {
                format!("%{b:02X}")
            };
            assert_eq!(mime(mode, &s).unwrap(), expected, "{mode} {b:02X}");
        }
        assert_eq!(mime("url-encode-full", &s).unwrap(), format!("%{b:02X}"));
    }
    let mixed = "~ +\r\nA/\r中\n";
    for (mode, expected) in [
        ("url-encode-line", "%7E%20+\r\nA%2F\r%E4%B8%AD\n"),
        ("url-encode-extended-line", "%7E%20%2B\r\nA%2F\r%E4%B8%AD\n"),
        ("url-encode-full-line", "%7E%20%2B\r\n%41%2F\r%E4%B8%AD\n"),
    ] {
        assert_eq!(mime(mode, mixed).unwrap(), expected);
        assert_eq!(mime("url-decode", expected).unwrap(), mixed);
    }
    assert_eq!(mime("url-decode", "+%2b%20%E4%b8%ad").unwrap(), "++ 中");
    for mode in ["url-decode", "url-encode-extended"] {
        if mode == "url-decode" {
            for invalid in ["%", "%Q0", "%FF"] {
                assert!(mime(mode, invalid).is_err());
            }
        } else {
            assert_eq!(mime(mode, "\t\n").unwrap(), "%09%0A");
        }
    }
}
#[test]
fn qp_transport_safe_whitespace_wrapping_and_binary_boundary() {
    // The trailing whitespace treatment is intentionally transport-safe,
    // not an assertion that the upstream encoder emits identical bytes.
    assert_eq!(
        mime("qp-encode", "a \t \r\nb \t").unwrap(),
        "a=20=09=20\r\nb=20=09"
    );
    assert_eq!(mime("qp-encode", "a=b").unwrap(), "a=3Db");
    for n in [74, 75, 76, 77, 150, 151, 152, 153] {
        let input = "A".repeat(n);
        let output = mime("qp-encode", &input).unwrap();
        assert!(output.split("\r\n").all(|line| line.len() <= 76));
        assert_eq!(mime("qp-decode", &output).unwrap(), input);
    }
    for (text, decoded) in [
        ("Ab=\r\nCd", "AbCd"),
        ("Q=\nP", "QP"),
        ("=e4=b8=ad", "中"),
        ("=E4=B8=AD", "中"),
        ("a\r\nb\nc\r", "a\r\nb\nc\r"),
    ] {
        assert_eq!(mime("qp-decode", text).unwrap(), decoded);
    }
    for invalid in ["=A", "=QZ", "=FF"] {
        assert!(mime("qp-decode", invalid).is_err());
    }
}
#[test]
fn converter_unsigned_widths_whitespace_case_and_safe_text() {
    // The six numeric command IDs are local extensions, not upstream menu
    // items. Keep wide unsigned conversions coherent rather than mimicking
    // Windows unsigned-long saturation or signed presentation.
    for (n, h, o, b) in [
        ("0", "0", "0", "0".to_owned()),
        ("255", "FF", "377", "1".repeat(8)),
        ("65535", "FFFF", "177777", "1".repeat(16)),
        ("4294967295", "FFFFFFFF", "37777777777", "1".repeat(32)),
        (
            "4294967296",
            "100000000",
            "40000000000",
            format!("1{}", "0".repeat(32)),
        ),
        (
            "18446744073709551615",
            "FFFFFFFFFFFFFFFF",
            "1777777777777777777777",
            "1".repeat(64),
        ),
    ] {
        assert_eq!(cv("dec-hex", &format!(" \t{n}\r\n")).unwrap(), h);
        assert_eq!(
            cv("hex-dec", &format!(" 0X{} ", h.to_ascii_lowercase())).unwrap(),
            n
        );
        assert_eq!(cv("dec-oct", n).unwrap(), o);
        assert_eq!(cv("oct-dec", &format!("\t0O{o}\n")).unwrap(), n);
        assert_eq!(cv("dec-bin", n).unwrap(), b);
        assert_eq!(cv("bin-dec", &format!(" 0B{b} ")).unwrap(), n);
    }
    for (id, input) in [
        ("dec-hex", "18446744073709551616"),
        ("hex-dec", "10000000000000000"),
        ("bin-dec", "2"),
        ("oct-dec", "8"),
        ("dec-hex", "1 2"),
        ("dec-hex", "-1"),
    ] {
        assert!(cv(id, input).is_err(), "{id}: {input}");
    }
    assert_eq!(cv("hex-decode", "41 62\r\n43").unwrap(), "AbC");
    assert_eq!(cv("hex-decode", "416243").unwrap(), "AbC");
    assert_eq!(cv("hex-decode", "0x41\t0X62:43").unwrap(), "AbC");
    assert!(cv("hex-decode", "FF").is_err());
    assert!(cv("hex-decode", "1").is_err());
}

#[test]
fn converter_default_width_eol_upstream_flags_and_legacy_config_migration() {
    use notepadcp_plugins::mime_converter::{
        parse_unsigned_radix, transform_with_format, HexFormat, DEFAULT_CONFIG,
    };
    let doc = "abcdefghijklmnop中";
    for eol in ["\n", "\r\n", "\r"] {
        let format = HexFormat::parse(DEFAULT_CONFIG)
            .unwrap()
            .with_line_ending(eol)
            .unwrap();
        let encode =
            |s: &str| transform_with_format("cpnotepad-converter.hex-encode", s, &format).unwrap();
        assert_eq!(
            encode(doc),
            format!("6162636465666768696A6B6C6D6E6F70{eol}E4B8AD")
        );
        assert_eq!(
            encode("abcdefghijklmnop"),
            format!("6162636465666768696A6B6C6D6E6F70{eol}")
        );
        // The byte-width fold may cross a UTF-8 scalar. Decoding must
        // reassemble every original byte before validating UTF-8.
        let split = "abcdefghijklmno中";
        assert_eq!(
            encode(split),
            format!("6162636465666768696A6B6C6D6E6FE4{eol}B8AD")
        );
        assert_eq!(
            transform_with_format("cpnotepad-converter.hex-decode", &encode(split), &format)
                .unwrap(),
            split
        );

        assert_eq!(
            transform_with_format("cpnotepad-converter.hex-decode", &encode(doc), &format).unwrap(),
            doc
        );
        assert_eq!(
            transform_with_format(
                "cpnotepad-converter.hex-decode",
                &encode("abcdefghijklmnop"),
                &format
            )
            .unwrap(),
            "abcdefghijklmnop"
        );
    }
    for (config, expected) in [
        (
            "[ascii2Hex]\ninsertSpace=1\nuppercase=0\nbytesPerLine=2",
            "41 7a\n21 ",
        ),
        (
            "[ascii2Hex]\ninsertSpace=0\nuppercase=0\nnbCharPerLine=0",
            "417a21",
        ),
        (
            "[ascii2Hex]\ninsertSpace=1\nuppercase=1\nbytesPerLine=0",
            "41 7A 21 ",
        ),
        (
            "[ascii2Hex]\nprefix=0x\nsuffix=;\nseparator=,\nuppercase=false",
            "0x41;,0x7a;,0x21;",
        ),
        ("[ascii2Hex]\nseparator=space\nuppercase=true", "41 7A 21"),
        ("[ascii2Hex]\nuppercase=false", "41 7a 21"),
        (
            "[ascii2Hex]\nseparator=space\nuppercase=true\nbytesPerLine=2",
            "41 7A\n21",
        ),
    ] {
        let format = HexFormat::parse(config).unwrap();
        let out = transform_with_format("cpnotepad-converter.hex-encode", "Az!", &format).unwrap();
        assert_eq!(out, expected, "{config}");
        assert_eq!(
            transform_with_format("cpnotepad-converter.hex-decode", &out, &format).unwrap(),
            "Az!"
        );
    }
    for config in [
        "[ascii2Hex]\nbytesPerLine=4097",
        "[ascii2Hex]\nbytesPerLine=-1",
        "[ascii2Hex]\nbytesPerLine=0\nnbCharPerLine=16",
        "[ascii2Hex]\ninsertSpace=1\nseparator=space",
        "[ascii2Hex]\ninsertSpace=2",
    ] {
        assert!(HexFormat::parse(config).is_err(), "{config}");
    }
    assert!(HexFormat::parse("[ascii2Hex]\nbytesPerLine=4096").is_ok());
    assert!(HexFormat::default().with_line_ending("arbitrary").is_err());
    assert_eq!(parse_unsigned_radix("  0Xff \r\n", 16).unwrap(), 255);
    assert_eq!(parse_unsigned_radix("0B11111111", 2).unwrap(), 255);
    assert_eq!(parse_unsigned_radix("0O377", 8).unwrap(), 255);
    assert_eq!(
        parse_unsigned_radix("FFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFF", 16).unwrap(),
        u128::MAX
    );
    assert!(parse_unsigned_radix("100000000000000000000000000000000", 16).is_err());
}
