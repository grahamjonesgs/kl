//! `klc gen-board MMIO_MAP.md OVERRIDES`: lib/board.kl, Kl `device`
//! declarations for KlaussCPU's devices, from the register tables of
//! klaussCPU's MMIO_MAP.md and a small hand-written overrides file
//! (lib/board.overrides) for what the tables don't say.
//!
//! The map is prose with tables, and the tables vary, so only what is
//! regular is read: a section heading `... NAME — base `0xADDR`` and, under
//! it, tables with `Offset`, `Reg` (or `Name`), `RW` (or `Access`) and
//! optionally `Width` and `Bits` columns. Rows that don't fit (an offset
//! range, a width like `64×8`, a heading row) are left out and listed in
//! the output. The overrides choose the sections, name the devices and
//! registers, and add the attributes and fields; every register they name
//! must be in its table, so a change to the map that breaks them is
//! caught. The result is compiled before it is printed.

use std::fmt::Write as _;
use std::process::ExitCode;

use crate::target::{Mmio, Target};

/// `klc gen-board MMIO_MAP.md OVERRIDES` (the paths as given, KF12).
pub fn main(args: &[std::ffi::OsString]) -> ExitCode {
    let [map_path, over_path] = args else {
        eprintln!("usage: klc gen-board MMIO_MAP.md OVERRIDES > board.kl");
        return ExitCode::from(2);
    };
    let read = |p: &std::ffi::OsString| std::fs::read_to_string(p).map_err(|e| format!("klc gen-board: can't read {}: {e}", std::path::Path::new(p).display()));
    let result = read(map_path).and_then(|map| read(over_path).map(|o| (map, o))).and_then(|(map, over)| generate(&map, &over));
    match result {
        // (A failed write: status 1, nothing said, KF12.)
        Ok(text) => {
            if crate::out(&text) { ExitCode::SUCCESS } else { ExitCode::from(1) }
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(1)
        }
    }
}

/// Generate board.kl and check that it compiles.
pub fn generate(map: &str, overrides: &str) -> Result<String, String> {
    let devices = parse_overrides(overrides)?;
    let sections = parse_map(map);
    let text = emit(&devices, &sections)?;
    let check = crate::driver::compile_text(
        "(check of the generated board.kl)".into(),
        "use board;\nfn main() {}\n".into(),
        Target::X86_64Linux,
        Mmio::Mock,
        false,
        None,
        false,
        &crate::modules::Files { library: &|n| (n == "board").then(|| text.clone()), read: &|_| None, context: &[] },
    );
    match check {
        Ok(_) => Ok(text),
        Err(e) => Err(format!("klc gen-board: the generated board.kl doesn't compile:\n{e}")),
    }
}

// ---- the overrides file ----------------------------------------------------

struct OvDevice {
    name: String,
    section: String,
    strip: Vec<String>,
    regs: Vec<OvReg>,
    /// `interrupt NAME N [ack DEV.REG = V]` lines: the name, the source
    /// and the acknowledge (as written).
    irqs: Vec<(String, u32, Option<String>)>,
}

#[derive(Default)]
struct OvReg {
    table: String,
    name: Option<String>,
    ty: Option<String>,
    attrs: Vec<&'static str>,
    fields: Option<String>,
    skip: bool,
    line: usize,
}

fn parse_overrides(text: &str) -> Result<Vec<OvDevice>, String> {
    let mut devices: Vec<OvDevice> = Vec::new();
    for (i, raw) in text.lines().enumerate() {
        let line_no = i + 1;
        let err = |m: &str| Err(format!("overrides:{line_no}: {m}"));
        let line = raw.trim_end();
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        if !line.starts_with(char::is_whitespace) {
            // device NAME "SECTION" [strip PREFIX...]
            let Some(rest) = line.strip_prefix("device ") else { return err("expected `device NAME \"SECTION\"`") };
            let (name, rest) = rest.trim().split_once(' ').unwrap_or((rest.trim(), ""));
            let rest = rest.trim();
            let Some(rest) = rest.strip_prefix('"') else { return err("expected the section's title in quotes") };
            let Some((section, rest)) = rest.split_once('"') else { return err("unterminated quotes") };
            let mut words = rest.split_whitespace();
            let mut strip = Vec::new();
            match words.next() {
                None => {}
                Some("strip") => strip.extend(words.map(String::from)),
                Some(w) => return err(&format!("unexpected `{w}` (expected `strip PREFIX...`)")),
            }
            devices.push(OvDevice { name: name.into(), section: section.into(), strip, regs: Vec::new(), irqs: Vec::new() });
            continue;
        }
        let Some(dev) = devices.last_mut() else { return err("a register line before any `device`") };
        if let Some(rest) = line.trim_start().strip_prefix("interrupt ") {
            // interrupt NAME N [ack DEV.REG = V]
            let mut words = rest.split_whitespace();
            let (Some(name), Some(n)) = (words.next(), words.next()) else {
                return err("`interrupt` takes a name and a source number");
            };
            let Ok(n) = n.parse::<u32>() else { return err(&format!("`{n}` isn't a source number")) };
            let ack = match words.next() {
                None => None,
                Some("ack") => {
                    let a: Vec<&str> = words.collect();
                    if a.len() != 3 || a[1] != "=" || !a[0].contains('.') {
                        return err("`ack` takes `DEVICE.REG = VALUE`");
                    }
                    Some(a.join(" "))
                }
                Some(w) => return err(&format!("unexpected `{w}` (expected `ack DEVICE.REG = VALUE`)")),
            };
            dev.irqs.push((name.to_string(), n, ack));
            continue;
        }
        // `fields` as a word: the rest of the line is the fields.
        let at = line.match_indices("fields").map(|(i, _)| i).find(|&i| {
            let before = line[..i].chars().next_back().is_none_or(char::is_whitespace);
            let after = line[i + "fields".len()..].chars().next().is_none_or(|c| c.is_whitespace() || c == '{');
            before && after
        });
        let (body, fields) = match at {
            Some(i) => (&line[..i], Some(line[i + "fields".len()..].trim().to_string())),
            None => (line, None),
        };
        let mut words = body.split_whitespace();
        let Some(table) = words.next() else { return err("a register line starts with the register's name in the table") };
        let mut reg = OvReg { table: table.to_string(), fields, line: line_no, ..OvReg::default() };
        while let Some(w) = words.next() {
            match w {
                "name" | "type" => {
                    let Some(v) = words.next() else { return err(&format!("`{w}` needs a value")) };
                    *(if w == "name" { &mut reg.name } else { &mut reg.ty }) = Some(v.to_string());
                }
                "consuming" => reg.attrs.push("consuming"),
                "trigger" => reg.attrs.push("trigger"),
                "shadowed" => reg.attrs.push("shadowed"),
                "linux" => reg.attrs.push("linux"),
                "waitable" => reg.attrs.push("waitable"),
                "skip" => reg.skip = true,
                _ => return err(&format!("unknown word `{w}`")),
            }
        }
        if let Some(f) = &reg.fields
            && !(f.starts_with('{') && f.ends_with('}'))
        {
            return err("`fields` takes `{ ... }` to the end of the line");
        }
        dev.regs.push(reg);
    }
    Ok(devices)
}

// ---- MMIO_MAP.md -------------------------------------------------------------

struct Section {
    title: String,
    base: u64,
    regs: Vec<Reg>,
    /// Rows that couldn't be read, as written.
    skipped: Vec<String>,
}

/// A register from a section's tables (rows with the same name merged).
struct Reg {
    name: String,
    offset: u64,
    read: Option<Option<u32>>,
    write: Option<Option<u32>>,
    bits: Option<String>,
}

/// Parse an integer such as `0xF002_0000` or `0x0010`.
fn hex(s: &str) -> Option<u64> {
    let d = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X"))?.replace('_', "");
    if d.is_empty() || !d.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    u64::from_str_radix(&d, 16).ok()
}

fn heading_level(line: &str) -> Option<usize> {
    let n = line.chars().take_while(|&c| c == '#').count();
    (n > 0 && line[n..].starts_with(' ')).then_some(n)
}

fn parse_map(text: &str) -> Vec<Section> {
    let lines: Vec<&str> = text.lines().collect();
    let mut sections = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let Some(level) = heading_level(line) else { continue };
        if let Some(at) = line.find(" — bases `") {
            // Several windows (Ethernet): not generated, but listed.
            sections.push(Section { title: line[level..at].trim().to_string(), base: 0, regs: Vec::new(), skipped: Vec::new() });
            continue;
        }
        let Some(at) = line.find(" — base `") else { continue };
        let title = line[level..at].trim().to_string();
        let rest = &line[at + " — base `".len()..];
        let Some(base) = rest.split('`').next().and_then(hex) else { continue };
        // The section runs to the next heading of the same or a higher level.
        let end = lines[i + 1..]
            .iter()
            .position(|l| heading_level(l).is_some_and(|n| n <= level))
            .map_or(lines.len(), |k| i + 1 + k);
        let mut sec = Section { title, base, regs: Vec::new(), skipped: Vec::new() };
        parse_tables(&lines[i + 1..end], &mut sec);
        sec.regs.sort_by_key(|r| r.offset);
        sections.push(sec);
    }
    sections
}

/// The cells of a table row. Only the leading columns are used, so a `|`
/// inside a later description doesn't matter.
fn cells(line: &str) -> Vec<String> {
    let t = line.trim();
    let t = t.strip_prefix('|').unwrap_or(t);
    t.split('|').map(|c| c.trim().to_string()).collect()
}

fn parse_tables(lines: &[&str], sec: &mut Section) {
    let mut k = 0;
    while k < lines.len() {
        let hdr = cells(lines[k]);
        let col = |names: &[&str]| hdr.iter().position(|h| names.contains(&h.as_str()));
        let (Some(off), Some(name), Some(mode)) = (col(&["Offset"]), col(&["Reg", "Name"]), col(&["RW", "Access"])) else {
            k += 1;
            continue;
        };
        if !lines[k].trim_start().starts_with('|') {
            k += 1;
            continue;
        }
        let (width, bits) = (col(&["Width"]), col(&["Bits"]));
        k += 2; // the header and the |---| line
        while k < lines.len() && lines[k].trim_start().starts_with('|') {
            let c = cells(lines[k]);
            k += 1;
            let get = |i: usize| c.get(i).map_or("", |s| s.as_str());
            let unquote = |s: &str| s.trim_matches('`').to_string();
            let (o, n) = (unquote(get(off)), unquote(get(name)));
            let row = format!("{} {}", get(off), get(name));
            let Some(offset) = hex(&o) else {
                if !o.is_empty() && !o.starts_with("**") {
                    sec.skipped.push(row);
                }
                continue;
            };
            let ok_name = !n.is_empty() && n.chars().all(|ch| ch.is_ascii_uppercase() || ch.is_ascii_digit() || ch == '_');
            let (r, w) = match get(mode) {
                "R" => (true, false),
                "W" => (false, true),
                "RW" | "R/W" => (true, true),
                _ => {
                    sec.skipped.push(row);
                    continue;
                }
            };
            let wv = match width.map(get) {
                None | Some("—" | "-" | "") => None,
                Some(s) => match s.parse::<u32>() {
                    Ok(v) if (1..=64).contains(&v) => Some(v),
                    _ => {
                        sec.skipped.push(row);
                        continue;
                    }
                },
            };
            if !ok_name {
                sec.skipped.push(row);
                continue;
            }
            let b = bits.map(get).filter(|s| !s.is_empty()).map(String::from);
            match sec.regs.iter_mut().find(|x| x.name == n) {
                Some(x) => {
                    // The same register listed for reads and for writes.
                    if r {
                        x.read = Some(wv);
                    }
                    if w {
                        x.write = Some(wv);
                    }
                    if x.offset != offset {
                        sec.skipped.push(format!("{row} (listed again at another offset)"));
                    }
                }
                None => sec.regs.push(Reg {
                    name: n,
                    offset,
                    read: r.then_some(wv),
                    write: w.then_some(wv),
                    bits: b,
                }),
            }
        }
    }
}

/// Fields from a Bits cell such as "`[11:8]` R, `[7:4]` G, `[3:0]` B".
fn bits_fields(cell: &str) -> Option<String> {
    let mut out = Vec::new();
    for part in cell.split(',') {
        let p = part.trim().replace('`', "");
        let (range, name) = p.strip_prefix('[')?.split_once(']')?;
        let name = name.trim().to_ascii_lowercase();
        if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return None;
        }
        out.push(match range.split_once(':') {
            Some((hi, lo)) => format!("{name}: bits {}..{}", hi.parse::<u32>().ok()?, lo.parse::<u32>().ok()?),
            None => format!("{name}: bit {}", range.parse::<u32>().ok()?),
        });
    }
    (!out.is_empty()).then(|| format!("{{ {} }}", out.join(", ")))
}

/// Is `s` a plain Kl identifier (not a keyword)?
fn is_ident(s: &str) -> bool {
    let mut d = crate::diag::Diags::default();
    let toks = crate::lexer::lex(s, 0, &mut d);
    toks.len() == 2 && matches!(toks[0].tok, crate::lexer::Tok::Ident(_)) && !d.has_errors()
}

fn emit(devices: &[OvDevice], sections: &[Section]) -> Result<String, String> {
    let mut out = String::new();
    out.push_str(
        "//! KlaussCPU's devices for Kl programs (`use board;`): lib/board.kl.\n\
         //!\n\
         //! GENERATED from klaussCPU's MMIO_MAP.md and lib/board.overrides by\n\
         //! `klc gen-board ../klaussCPU/MMIO_MAP.md lib/board.overrides > lib/board.kl`.\n\
         //! Don't edit it; change the overrides (or the map) and regenerate.\n\
         //!\n\
         //! Registers marked `linux` are the ones /dev/klausscpu-mmio allows, so\n\
         //! klausscpu-linux programs may use them; bare-metal programs may use all.\n\
         //! `waitable` ones the driver can wait on in the kernel (`wait change`).\n",
    );
    let mut errors = Vec::new();
    let mut used_sections = Vec::new();
    let mut body = String::new();
    for dev in devices {
        let matches: Vec<&Section> = sections.iter().filter(|s| s.title.starts_with(&dev.section)).collect();
        let sec = match matches.as_slice() {
            [s] => *s,
            [] => {
                errors.push(format!("device {}: no section of the map is titled \"{}...\"", dev.name, dev.section));
                continue;
            }
            _ => {
                errors.push(format!("device {}: more than one section is titled \"{}...\"", dev.name, dev.section));
                continue;
            }
        };
        used_sections.push(sec.title.clone());
        for o in &dev.regs {
            if !sec.regs.iter().any(|r| r.name == o.table) {
                errors.push(format!("overrides:{}: {} isn't in the tables of \"{}\"", o.line, o.table, sec.title));
            }
        }
        // Registers are 64-bit doublewords: addr[15:0] is the offset in the
        // device's 64 KiB window, which is what the tables give.
        let base = sec.base & !0xFFFF;
        let _ = writeln!(body, "\n/// {}: MMIO_MAP.md's section \"{}\", base 0x{:X}.", dev.name, sec.title, sec.base);
        let _ = writeln!(body, "device {} at 0x{:04X}_{:04X} {{", dev.name, base >> 16, base & 0xFFFF);
        for r in &sec.regs {
            let ov = dev.regs.iter().find(|o| o.table == r.name);
            if ov.is_some_and(|o| o.skip) {
                continue;
            }
            if r.offset < sec.base & 0xFFFF {
                errors.push(format!("{}: offset 0x{:X} is below the section's base 0x{:X}", r.name, r.offset, sec.base));
            }
            let name = match ov.and_then(|o| o.name.clone()) {
                Some(n) => n,
                None => {
                    let stripped = dev.strip.iter().find_map(|p| r.name.strip_prefix(p.as_str())).unwrap_or(&r.name);
                    stripped.to_ascii_lowercase()
                }
            };
            if !is_ident(&name) {
                errors.push(format!("{}: `{name}` isn't a valid Kl name; give it a `name`", r.name));
                continue;
            }
            let attrs: Vec<&str> = ov.map_or(Vec::new(), |o| o.attrs.clone());
            let trigger = attrs.contains(&"trigger");
            let given = ov.and_then(|o| o.ty.clone());
            let side = |w: Option<u32>| -> Result<Option<String>, String> {
                match (&given, w) {
                    (Some(t), _) => Ok(Some(t.clone())),
                    (None, _) if trigger => Ok(None),
                    (None, Some(w)) => Ok(Some(format!("u{w}"))),
                    (None, None) => Err(format!("{}: the table gives no width; give it a `type`", r.name)),
                }
            };
            let (rs, ws) = match (r.read.map(side), r.write.map(side)) {
                (Some(Err(e)), _) | (_, Some(Err(e))) => {
                    errors.push(e);
                    continue;
                }
                (a, b) => (a.map(Result::unwrap), b.map(Result::unwrap)),
            };
            let mode = |m: &str, t: &Option<String>| match t {
                Some(t) => format!("{m} {t}"),
                None => m.to_string(),
            };
            let modes = match (&rs, &ws) {
                (Some(a), Some(b)) if a == b => mode("RW", a),
                (Some(a), Some(b)) => format!("{}, {}", mode("W", b), mode("R", a)),
                (Some(a), None) => mode("R", a),
                (None, Some(b)) => mode("W", b),
                (None, None) => unreachable!("a row has a mode"),
            };
            let fields = ov.and_then(|o| o.fields.clone()).or_else(|| r.bits.as_deref().and_then(bits_fields));
            let mut line = format!("    reg {name} : {modes} @ 0x{:02X}", r.offset);
            for a in &attrs {
                let _ = write!(line, " {a}");
            }
            match fields {
                Some(f) => {
                    let _ = write!(line, " {f}");
                }
                None => line.push(';'),
            }
            let _ = writeln!(body, "{line:<60} // {}", r.name);
        }
        for (name, n, ack) in &dev.irqs {
            let line = match ack {
                Some(a) => format!("    interrupt {name} = {n} ack {a};"),
                None => format!("    interrupt {name} = {n};"),
            };
            let _ = writeln!(body, "{line:<60} // interrupt source {n}");
        }
        for s in &sec.skipped {
            let _ = writeln!(body, "    // not generated: {s}");
        }
        body.push_str("}\n");
    }
    if !errors.is_empty() {
        return Err(format!("klc gen-board:\n  {}", errors.join("\n  ")));
    }
    let others: Vec<&str> = sections.iter().map(|s| s.title.as_str()).filter(|t| !used_sections.iter().any(|u| u == t)).collect();
    out.push_str("//!\n//! Sections of the map not generated (not in the overrides):\n");
    for t in others {
        let _ = writeln!(out, "//! - {t}");
    }
    out.push_str(&body);
    Ok(out)
}
