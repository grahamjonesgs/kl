// unicode_check.sh's reference (SH6b's review, m8.2): for every scalar value, what Rust's char
// and str functions give, one line each; unicode_check.sh's Kl program prints the same from
// klk/unicode.kl, and the two must be byte-identical.
use std::io::Write;
fn main() {
    let mut o = Vec::new();
    for cp in 0u32..=0x10FFFF {
        let Some(c) = char::from_u32(cp) else { continue };
        let b = |x: bool| if x { "1" } else { "0" };
        write!(o, "{} {}{}{} ", cp, b(c.is_whitespace()), b(c.is_control()), b(c.is_alphanumeric())).unwrap();
        let l: String = c.to_lowercase().collect();
        let ctx = [format!("AΣ{c}"), format!("A{c}Σ"), format!("{c}Σ"), format!("AΣ{c}A"), format!("A{c}{c}Σ"), format!("Σ{c}"), format!("{c}AΣ{c}")];
        write!(o, "{}|", l).unwrap();
        for t in &ctx { write!(o, "{}|", t.to_lowercase()).unwrap(); }
        let t = format!(" {c}x{c} ");
        write!(o, "{}|{}|{}|{}\n", t.trim(), t.trim_start(), t.trim_end(), format!("{c}{c}").trim()).unwrap();
    }
    std::io::stdout().write_all(&o).unwrap();
}
