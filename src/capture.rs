//! `KLC_TEST_CAPTURE=DIR` (self-hosting SH6a0; SH6's design §2.1 6–7), in
//! the in-crate tests only (`cfg(test)`): the inputs the tests give klc's
//! front end, formatter and Markdown renderer, written as files, for klk's
//! forms (tests/fmt, tests/doc/md) and SH6i's golden dumps of the checker
//! unit tests.
//!
//! Each input goes to DIR/KIND/TEST/DIGEST.EXT (TEST: the test thread's
//! name; DIGEST: 16 hex digits of the text's FNV-1a), and a line
//! `DIGEST\tMETA` to DIR/KIND/TEST/index.tsv (the options it was given).

use std::io::Write;

fn fnv(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// The test's name (the thread's; `-` off a test thread).
pub fn test_name() -> String {
    std::thread::current().name().unwrap_or("-").replace("::", ".")
}

/// Write one input of kind `kind`.
pub fn input(kind: &str, ext: &str, text: &str, meta: &str) {
    let Some(dir) = std::env::var_os("KLC_TEST_CAPTURE") else { return };
    let d = std::path::Path::new(&dir).join(kind).join(test_name());
    if std::fs::create_dir_all(&d).is_err() {
        return;
    }
    let h = format!("{:016x}", fnv(text.as_bytes()));
    let f = d.join(format!("{h}.{ext}"));
    if f.exists() {
        return;
    }
    let _ = std::fs::write(&f, text);
    if let Ok(mut ix) = std::fs::OpenOptions::new().create(true).append(true).open(d.join("index.tsv")) {
        let _ = writeln!(ix, "{h}\t{meta}");
    }
}
