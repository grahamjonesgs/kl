// The code points >= 0x80 that Rust's `{:?}` of a str escapes as \u{..}:
// ranges, one `lo hi` per line.
fn main() {
    let mut start: Option<u32> = None;
    for cp in 0x80u32..=0x10FFFF {
        let esc = match char::from_u32(cp) {
            Some(c) => {
                let s = c.to_string();
                format!("{:?}", s) != format!("\"{}\"", s)
            }
            None => false, // surrogates: not chars
        };
        match (esc, start) {
            (true, None) => start = Some(cp),
            (false, Some(lo)) => { println!("{lo} {}", cp - 1); start = None; }
            _ => {}
        }
    }
    if let Some(lo) = start { println!("{lo} {}", 0x10FFFFu32); }
}
