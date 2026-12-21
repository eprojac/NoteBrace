//! What bytes mean, which files they start, and how they are written down.

use notebrace_bytes::form::Form;
use notebrace_bytes::known::known;
use notebrace_bytes::meaning::{Meaning, meanings};

fn of(bytes: &[u8], name: &str) -> (Option<String>, Option<String>) {
    let Meaning { little, big, .. } = meanings(bytes).into_iter().find(|m| m.name == name).unwrap();
    (little, big)
}

fn says(bytes: &[u8], name: &str) -> (String, String) {
    let (little, big) = of(bytes, name);
    (little.unwrap_or_default(), big.unwrap_or_default())
}

#[track_caller]
fn check(bytes: &[u8], name: &str, little: &str, big: &str) {
    assert_eq!(says(bytes, name), (little.to_owned(), big.to_owned()), "{name}");
}

#[test]
fn numbers_in_both_orders() {
    let bytes = [0xFE, 0xFF, 0xFF, 0xFF, 0x01, 0x02, 0x03, 0x80];
    check(&bytes, "Binary", "1111 1110", "1111 1110");
    check(&bytes, "Signed 8 bits", "-2", "-2");
    check(&bytes, "Unsigned 8 bits", "254", "254");
    check(&bytes, "Signed 16 bits", "-2", "-257");
    check(&bytes, "Unsigned 16 bits", "65534", "65279");
    check(&bytes, "Signed 32 bits", "-2", "-16777217");
    check(&bytes, "Unsigned 32 bits", "4294967294", "4278190079");
    check(&bytes, "Signed 64 bits", &i64::from_le_bytes(bytes).to_string(), &i64::from_be_bytes(bytes).to_string());
    check(&bytes, "Unsigned 64 bits", &u64::from_le_bytes(bytes).to_string(), &u64::from_be_bytes(bytes).to_string());
    check(&1.5f32.to_le_bytes(), "Float 32 bits", "1.5", "6.8965e-41");
    check(&(-0.1f64).to_be_bytes(), "Float 64 bits", &format!("{:e}", f64::from_le_bytes((-0.1f64).to_be_bytes())), "-0.1");
    check(&f64::NAN.to_le_bytes(), "Float 64 bits", "NaN", &format!("{:e}", f64::from_be_bytes(f64::NAN.to_le_bytes())));
    check(&1e30f32.to_le_bytes(), "Float 32 bits", "1e30", &says(&1e30f32.to_le_bytes(), "Float 32 bits").1);
}

#[test]
fn too_few_bytes_mean_nothing() {
    for count in 0..8 {
        let bytes = vec![0x41; count];
        for m in meanings(&bytes) {
            let needs = match m.name {
                "Signed 16 bits" | "Unsigned 16 bits" | "UTF-16" => 2,
                n if n.contains("32") || n == "Date, seconds" => 4,
                n if n.contains("64") || n == "Date, milliseconds" => 8,
                _ => 1,
            };
            assert!(m.little.is_some() == (count >= needs) || m.name == "Date, milliseconds", "{} of {count} bytes", m.name);
        }
    }
}

#[test]
fn characters() {
    check("\u{e9}".as_bytes(), "UTF-8", "\u{e9}  U+00E9", "\u{e9}  U+00E9");
    check("\u{1F34B}".as_bytes(), "UTF-8", "\u{1F34B}  U+1F34B", "\u{1F34B}  U+1F34B");
    check(b"\n", "UTF-8", "U+000A", "U+000A");
    assert_eq!(of(&[0xE9, 0x41, 0x41], "UTF-8"), (None, None));
    assert_eq!(of(&[0xE2, 0x82], "UTF-8"), (None, None), "cut off");
    check(&[0x41, 0x00], "UTF-16", "A  U+0041", "\u{4100}  U+4100");
    check(&[0x3C, 0xD8, 0x4B, 0xDF], "UTF-16", "\u{1F34B}  U+1F34B", "\u{3CD8}  U+3CD8");
    assert_eq!(of(&[0x3C, 0xD8], "UTF-16").0, None, "half of a pair");
}

#[test]
fn dates() {
    check(&1_766_188_800u32.to_le_bytes(), "Date, seconds", "2025-12-20 00:00:00 UTC", &says(&1_766_188_800u32.to_le_bytes(), "Date, seconds").1);
    check(&0u32.to_le_bytes(), "Date, seconds", "1970-01-01 00:00:00 UTC", "1970-01-01 00:00:00 UTC");
    check(&951_782_400u32.to_be_bytes(), "Date, seconds", &says(&951_782_400u32.to_be_bytes(), "Date, seconds").0, "2000-02-29 00:00:00 UTC");
    let of_ms = |ms: i64| of(&ms.to_le_bytes(), "Date, milliseconds").0;
    assert_eq!(of_ms(1_709_251_199_999).unwrap(), "2024-02-29 23:59:59.999 UTC");
    assert_eq!(of_ms(-1).unwrap(), "1969-12-31 23:59:59.999 UTC");
    assert_eq!(of_ms(-62_135_596_800_000).unwrap(), "0001-01-01 00:00:00 UTC");
    assert_eq!(of_ms(253_402_300_799_000).unwrap(), "9999-12-31 23:59:59 UTC");
    for far in [253_402_300_800_000, -62_135_596_800_001, i64::MAX, i64::MIN] {
        assert_eq!(of_ms(far), None, "{far}");
    }
}

#[test]
fn every_form() {
    let run: &[&[u8]] = &[b"\xde\xad\"\\\n"];
    assert_eq!(Form::Hex.write(run), "de ad 22 5c 0a");
    assert_eq!(Form::C.write(run), "unsigned char bytes[5] = {\n    0xde, 0xad, 0x22, 0x5c, 0x0a,\n};");
    assert_eq!(Form::Rust.write(run), "let bytes: [u8; 5] = [\n    0xde, 0xad, 0x22, 0x5c, 0x0a,\n];");
    assert_eq!(Form::Python.write(run), "b\"\\xde\\xad\\\"\\\\\\n\"");
    assert_eq!(Form::Python.write(&[b"a b\t\r"]), "b\"a b\\t\\r\"");
    assert_eq!(Form::Rust.write(&[&[0; 13]]).lines().count(), 4);
    for (bytes, want) in [(&b"f"[..], "Zg=="), (b"fo", "Zm8="), (b"foo", "Zm9v"), (b"foobar", "Zm9vYmFy"), (b"\xff\xfe\xfd", "//79")] {
        assert_eq!(Form::Base64.write(&[bytes]), want);
    }
    assert_eq!(Form::Text.write(&["caf\u{e9}\tb\n".as_bytes()]), "caf\u{e9}\tb\n");
    assert_eq!(Form::Text.write(&[b"a\0b\x01\xff"]), "a.b.\u{fffd}");
    assert_eq!(Form::Text.write(&[b"w\0i\0d\0e\0"]), "wide");
    let rows: &[&[u8]] = &[&[1, 2], &[3, 4]];
    assert_eq!(Form::Hex.write(rows), "01 02\n03 04");
    assert_eq!(Form::C.write(rows), "unsigned char bytes[4] = {\n    0x01, 0x02,\n    0x03, 0x04,\n};");
    assert_eq!(Form::Python.write(rows), "(\n    b\"\\x01\\x02\"\n    b\"\\x03\\x04\"\n)");
    for name in ["hex", "text", "c", "rust", "python", "base64"] {
        assert!(Form::by_name(name).is_some());
    }
    assert_eq!(Form::by_name("morse"), None);
}

#[test]
fn files_are_known_by_their_first_bytes() {
    let is = |head: &[u8]| known(head).map(|k| (k.name, k.picture));
    assert_eq!(is(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"), Some(("PNG picture", true)));
    assert_eq!(is(b"RIFF\x10\0\0\0WEBPVP8 "), Some(("WebP picture", true)));
    assert_eq!(is(b"RIFF\x10\0\0\0WAVEfmt "), Some(("WAV sound", false)));
    assert_eq!(is(b"PK\x03\x04\x14\0"), Some(("ZIP archive", false)));
    assert_eq!(is(b"SQLite format 3\0"), Some(("SQLite database", false)));
    assert_eq!(is(b"\0\0\0\x20ftypisom"), Some(("MPEG-4 film", false)));
    assert_eq!(is(b"\x7fELF\x02"), Some(("Linux program or library", false)));
    assert_eq!(is(b"wOF2"), Some(("WOFF2 font", false)));
    for nothing in [&b""[..], b"B", b"BMW is a car maker", b"hello", &[0; 600]] {
        assert_eq!(is(nothing), None);
    }
    let mut program = vec![0; 0x84];
    program[..2].copy_from_slice(b"MZ");
    program[0x3C] = 0x80;
    program[0x80..].copy_from_slice(b"PE\0\0");
    assert_eq!(is(&program), Some(("Windows program or library", false)));
    program[0x80] = 0;
    assert_eq!(is(&program), Some(("DOS program", false)));
    assert_eq!(is(&program[..0x82]), Some(("Windows or DOS program", false)), "the part that tells is further on");
    let mut tar = vec![b'a'; 512];
    tar[257..262].copy_from_slice(b"ustar");
    assert_eq!(is(&tar), Some(("tar archive", false)));
}
