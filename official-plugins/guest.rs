// SPDX-License-Identifier: MIT
//! Original bounded pure-text implementations; no Notepad++ source or ABI.
#![no_std]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    core::arch::wasm32::unreachable()
}
const HEX: &[u8; 16] = b"0123456789ABCDEF";
const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
static mut SNAPSHOT: [u8; 262144] = [0; 262144];
struct Out<'a> {
    b: &'a mut [u8],
    n: usize,
}
impl Out<'_> {
    fn put(&mut self, x: &[u8]) -> Option<()> {
        let end = self.n.checked_add(x.len())?;
        self.b.get_mut(self.n..end)?.copy_from_slice(x);
        self.n = end;
        Some(())
    }
    fn byte(&mut self, x: u8) -> Option<()> {
        self.put(&[x])
    }
    fn hex(&mut self, x: u8) -> Option<()> {
        self.put(&[HEX[(x >> 4) as usize], HEX[(x & 15) as usize]])
    }
    fn number(&mut self, mut value: u64, radix: u64) -> Option<()> {
        let mut bytes = [0; 64];
        let mut p = bytes.len();
        loop {
            p = p.checked_sub(1)?;
            bytes[p] = HEX[(value % radix) as usize];
            value /= radix;
            if value == 0 {
                break;
            }
        }
        self.put(&bytes[p..])
    }
}
fn transform(
    buf: &mut [u8],
    len: usize,
    f: impl FnOnce(&[u8], &mut Out) -> Option<()>,
) -> Option<usize> {
    if len > 262144 {
        return None;
    }
    // Safety: the SDK runs a fresh, single-threaded, non-reentrant guest for each call.
    // Separate scratch avoids aliasing the input with expanding output.
    let snapshot = unsafe { &mut *core::ptr::addr_of_mut!(SNAPSHOT) };
    snapshot[..len].copy_from_slice(buf.get(..len)?);
    let mut out = Out { b: buf, n: 0 };
    f(&snapshot[..len], &mut out)?;
    Some(out.n)
}
fn from_hex(x: u8) -> Option<u8> {
    match x {
        b'0'..=b'9' => Some(x - b'0'),
        b'A'..=b'F' => Some(x - b'A' + 10),
        b'a'..=b'f' => Some(x - b'a' + 10),
        _ => None,
    }
}
fn b64_value(x: u8) -> Option<u8> {
    match x {
        b'A'..=b'Z' => Some(x - b'A'),
        b'a'..=b'z' => Some(x - b'a' + 26),
        b'0'..=b'9' => Some(x - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}
#[cfg(feature = "mime")]
fn base64_encode(b: &mut [u8], n: usize) -> Option<usize> {
    transform(b, n, |input, o| {
        for group in input.chunks(3) {
            let a = group[0];
            let b = *group.get(1).unwrap_or(&0);
            let c = *group.get(2).unwrap_or(&0);
            o.put(&[
                B64[(a >> 2) as usize],
                B64[((a & 3) << 4 | b >> 4) as usize],
                if group.len() > 1 {
                    B64[((b & 15) << 2 | c >> 6) as usize]
                } else {
                    b'='
                },
                if group.len() > 2 {
                    B64[(c & 63) as usize]
                } else {
                    b'='
                },
            ])?;
        }
        Some(())
    })
}
#[cfg(feature = "mime")]
fn base64_decode(b: &mut [u8], n: usize) -> Option<usize> {
    transform(b, n, |input, o| {
        let mut group = [0; 4];
        let mut pos = 0;
        let mut ended = false;
        for &x in input {
            if x.is_ascii_whitespace() {
                continue;
            }
            if ended {
                return None;
            }
            group[pos] = x;
            pos += 1;
            if pos == 4 {
                let a = b64_value(group[0])?;
                let b = b64_value(group[1])?;
                o.byte(a << 2 | b >> 4)?;
                if group[2] == b'=' {
                    if group[3] != b'=' || b & 15 != 0 {
                        return None;
                    }
                    ended = true;
                } else {
                    let c = b64_value(group[2])?;
                    o.byte(b << 4 | c >> 2)?;
                    if group[3] == b'=' {
                        if c & 3 != 0 {
                            return None;
                        }
                        ended = true;
                    } else {
                        o.byte(c << 6 | b64_value(group[3])?)?;
                    }
                }
                pos = 0;
            }
        }
        if pos != 0 {
            return None;
        }
        Some(())
    })
}
#[cfg(feature = "mime")]
fn url_encode(b: &mut [u8], n: usize) -> Option<usize> {
    transform(b, n, |input, o| {
        for &x in input {
            if x.is_ascii_alphanumeric() || matches!(x, b'-' | b'.' | b'_' | b'~') {
                o.byte(x)?
            } else {
                o.byte(b'%')?;
                o.hex(x)?
            }
        }
        Some(())
    })
}
#[cfg(feature = "mime")]
fn url_decode(b: &mut [u8], n: usize) -> Option<usize> {
    transform(b, n, |input, o| {
        let mut i = 0;
        while i < input.len() {
            let x = input[i];
            i += 1;
            if x == b'%' {
                let a = from_hex(*input.get(i)?)?;
                let c = from_hex(*input.get(i + 1)?)?;
                i += 2;
                o.byte(a << 4 | c)?;
            } else {
                o.byte(x)?
            }
        }
        Some(())
    })
}
#[cfg(feature = "mime")]
fn qp_encode(b: &mut [u8], n: usize) -> Option<usize> {
    transform(b, n, |input, o| {
        // Encode every byte; insert standards-compliant soft breaks before the
        // 26th triplet (<=76 characters per line). This preserves original bytes.
        for (i, &x) in input.iter().enumerate() {
            if i > 0 && i % 25 == 0 {
                o.put(b"=\r\n")?
            }
            o.byte(b'=')?;
            o.hex(x)?;
        }
        Some(())
    })
}
#[cfg(feature = "mime")]
fn qp_decode(b: &mut [u8], n: usize) -> Option<usize> {
    transform(b, n, |input, o| {
        let mut i = 0;
        while i < input.len() {
            let x = input[i];
            i += 1;
            if x != b'=' {
                o.byte(x)?;
                continue;
            }
            if input.get(i..i + 2) == Some(b"\r\n") {
                i += 2;
                continue;
            }
            if input.get(i) == Some(&b'\n') {
                i += 1;
                continue;
            }
            let a = from_hex(*input.get(i)?)?;
            let c = from_hex(*input.get(i + 1)?)?;
            i += 2;
            o.byte(a << 4 | c)?;
        }
        Some(())
    })
}
#[cfg(feature = "converter")]
fn hex_encode(b: &mut [u8], n: usize) -> Option<usize> {
    transform(b, n, |input, o| {
        for (i, &x) in input.iter().enumerate() {
            if i > 0 {
                o.byte(b' ')?
            }
            o.hex(x)?
        }
        Some(())
    })
}
#[cfg(feature = "converter")]
fn hex_decode(b: &mut [u8], n: usize) -> Option<usize> {
    transform(b, n, |input, o| {
        let mut high = None;
        for &x in input {
            if x.is_ascii_whitespace() {
                continue;
            }
            let v = from_hex(x)?;
            if let Some(h) = high.take() {
                o.byte(h << 4 | v)?
            } else {
                high = Some(v)
            }
        }
        if high.is_some() {
            return None;
        }
        Some(())
    })
}
#[cfg(feature = "converter")]
fn number(b: &mut [u8], n: usize, from: u64, to: u64) -> Option<usize> {
    transform(b, n, |input, o| {
        let mut s = input.trim_ascii();
        if from == 16 && (s.starts_with(b"0x") || s.starts_with(b"0X"))
            || from == 2 && (s.starts_with(b"0b") || s.starts_with(b"0B"))
            || from == 8 && (s.starts_with(b"0o") || s.starts_with(b"0O"))
        {
            s = &s[2..]
        }
        if s.is_empty() {
            return None;
        }
        let mut value = 0u64;
        for &x in s {
            let k = from_hex(x)? as u64;
            if k >= from {
                return None;
            }
            value = value.checked_mul(from)?.checked_add(k)?;
        }
        o.number(value, to)
    })
}
#[cfg(feature = "converter")]
fn dec_hex(b: &mut [u8], n: usize) -> Option<usize> {
    number(b, n, 10, 16)
}
#[cfg(feature = "converter")]
fn hex_dec(b: &mut [u8], n: usize) -> Option<usize> {
    number(b, n, 16, 10)
}
#[cfg(feature = "converter")]
fn dec_bin(b: &mut [u8], n: usize) -> Option<usize> {
    number(b, n, 10, 2)
}
#[cfg(feature = "converter")]
fn bin_dec(b: &mut [u8], n: usize) -> Option<usize> {
    number(b, n, 2, 10)
}
#[cfg(feature = "converter")]
fn dec_oct(b: &mut [u8], n: usize) -> Option<usize> {
    number(b, n, 10, 8)
}
#[cfg(feature = "converter")]
fn oct_dec(b: &mut [u8], n: usize) -> Option<usize> {
    number(b, n, 8, 10)
}
#[cfg(feature = "export")]
fn html(b: &mut [u8], n: usize) -> Option<usize> {
    transform(b, n, |input, o| {
        o.put(b"<!doctype html>\n<html><head><meta charset=\"utf-8\"><title>NotepadCP export</title></head><body><pre>")?;
        for &x in input {
            match x {
                b'&' => o.put(b"&amp;")?,
                b'<' => o.put(b"&lt;")?,
                b'>' => o.put(b"&gt;")?,
                _ => o.byte(x)?,
            }
        }
        o.put(b"</pre></body></html>\n")
    })
}
#[cfg(feature = "export")]
fn rtf(b: &mut [u8], n: usize) -> Option<usize> {
    transform(b, n, |input, o| {
        o.put(b"{\\rtf1\\ansi\\uc1{\\fonttbl{\\f0 Courier New;}}\\f0 ")?;
        let s = core::str::from_utf8(input).ok()?;
        let mut chars = s.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    o.put(b"\\par\n")?
                }
                '\n' => o.put(b"\\par\n")?,
                '\t' => o.put(b"\\tab ")?,
                '\\' | '{' | '}' => {
                    o.byte(b'\\')?;
                    o.byte(c as u8)?
                }
                c if c.is_ascii() && !c.is_control() => o.byte(c as u8)?,
                c => {
                    let mut units = [0u16; 2];
                    for &mut unit in c.encode_utf16(&mut units) {
                        let signed = unit as i16 as i32;
                        o.put(b"\\u")?;
                        if signed < 0 {
                            o.byte(b'-')?
                        }
                        o.number(signed.unsigned_abs() as u64, 10)?;
                        o.byte(b'?')?;
                    }
                }
            }
        }
        o.byte(b'}')
    })
}
#[cfg(feature = "mime")]
notepadcp_plugin_sdk::selection_plugin!(1048576;base64_encode_cmd=>base64_encode,base64_decode_cmd=>base64_decode,url_encode_cmd=>url_encode,url_decode_cmd=>url_decode,qp_encode_cmd=>qp_encode,qp_decode_cmd=>qp_decode);
#[cfg(feature = "converter")]
notepadcp_plugin_sdk::selection_plugin!(1048576;hex_encode_cmd=>hex_encode,hex_decode_cmd=>hex_decode,dec_hex_cmd=>dec_hex,hex_dec_cmd=>hex_dec,dec_bin_cmd=>dec_bin,bin_dec_cmd=>bin_dec,dec_oct_cmd=>dec_oct,oct_dec_cmd=>oct_dec);
#[cfg(feature = "export")]
notepadcp_plugin_sdk::selection_plugin!(1048576;html_cmd=>html,rtf_cmd=>rtf);
