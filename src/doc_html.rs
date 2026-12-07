//! `klc doc`'s HTML (milestone G): a site of pages (an index, a page per
//! module, the built-ins, each module's source), or one fragment for the
//! guide's appendix.
//!
//! Every page is self-contained: its style sheet, script and the logo (a
//! data URL) are in it, and it fetches nothing. The look is the guide's
//! (tools/build-guide-html.py): its colours, fonts (as local font stacks),
//! dark mode and Kl colouring classes (`tok-kw`...). Each page has a
//! sidebar of its items and a search box over every item of the site
//! (plain JavaScript, its index in the page).

use std::fmt::Write as _;

use crate::doc::{Device, Doc, Item, Kind, Link, Member, Page, Piece, Set};
use crate::doc_builtins::{BUILTINS, Builtin, GROUPS};
use crate::markdown::{self, escape};

const LOGO: &[u8] = include_bytes!("../editors/vscode/images/icon.png");

/// Where something is rendered: links within a page are `#anchor`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Here {
    Page(usize),
    Builtins,
    Index,
}

struct R<'a> {
    set: &'a Set,
    /// One fragment (anchors prefixed, links within it) rather than a site.
    frag: bool,
    source_url: Option<&'a str>,
}

fn base64(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

/// A JavaScript string literal, safe inside a `<script>`.
fn js_str(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '<' => out.push_str("\\u003c"),
            '>' => out.push_str("\\u003e"),
            '&' => out.push_str("\\u0026"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// An address as the board's documents write it: `0xF003_0020`.
fn addr(v: u128) -> String {
    if v <= 0xFFFF_FFFF { format!("0x{:04X}_{:04X}", v >> 16, v & 0xFFFF) } else { format!("0x{v:X}") }
}

impl R<'_> {
    fn page_key(&self, page: Option<usize>) -> String {
        page.map_or("builtins".to_string(), |p| self.set.pages[p].file.trim_end_matches(".html").to_string())
    }

    /// The `id` of anchor `a` of a page.
    fn id(&self, page: Option<usize>, a: &str) -> String {
        if self.frag { format!("kldoc-{}-{a}", self.page_key(page)) } else { a.to_string() }
    }

    fn href(&self, here: Here, l: &Link) -> String {
        if self.frag {
            return format!("#{}", self.id(l.page, &l.anchor));
        }
        let same = match (here, l.page) {
            (Here::Page(p), Some(q)) => p == q,
            (Here::Builtins, None) => true,
            _ => false,
        };
        if same {
            return format!("#{}", l.anchor);
        }
        let file = l.page.map_or("builtins.html", |p| self.set.pages[p].file.as_str());
        format!("{file}#{}", l.anchor)
    }

    fn sig(&self, here: Here, ps: &[Piece]) -> String {
        let mut out = String::new();
        for p in ps {
            let t = escape(&p.text);
            let inner = if p.class.is_empty() { t } else { format!("<span class=\"tok-{}\">{t}</span>", p.class) };
            match &p.link {
                Some(l) => {
                    let _ = write!(out, "<a href=\"{}\">{inner}</a>", escape(&self.href(here, l)));
                }
                None => out.push_str(&inner),
            }
        }
        out
    }

    /// A doc comment as HTML; `h1` the level of its `#` headings.
    fn md(&self, here: Here, module: Option<usize>, text: &str, h1: usize) -> String {
        let link = |t: &str| self.set.resolve(module, t).map(|l| self.href(here, &l));
        markdown::to_html(text, &link, h1)
    }

    fn src_href(&self, p: usize, line: usize) -> Option<String> {
        let page = &self.set.pages[p];
        if self.frag {
            // A library's path is lib/NAME.kl; a program's file, relative to
            // the program's directory, or none if it is outside it.
            let rel = if page.builtin { Some(page.path.as_str()) } else { page.path.strip_prefix(self.set.base_dir.as_str()) };
            let rel = rel.filter(|r| !r.starts_with('/') && !r.split('/').any(|c| c == ".."));
            return self.source_url.zip(rel).map(|(u, r)| format!("{u}{r}#L{line}"));
        }
        Some(format!("{}#L{line}", page.src_file))
    }

    fn src_link(&self, p: usize, line: usize) -> String {
        match self.src_href(p, line) {
            Some(h) => format!("<a class=\"src\" href=\"{}\" title=\"{}, line {line}\">source</a>", escape(&h), escape(&self.set.pages[p].path)),
            None => String::new(),
        }
    }

    /// One item: its heading, signature, doc, members and methods. `h`:
    /// the heading level.
    fn item(&self, p: usize, it: &Item, h: usize) -> String {
        let here = if self.frag { Here::Index } else { Here::Page(p) };
        let m = Some(self.set.pages[p].m);
        let id = self.id(Some(p), &it.id);
        let mut out = String::new();
        let _ = write!(out, "<section class=\"item\" id=\"{}\">\n<div class=\"item-head\"><span class=\"kind\">{}</span>", escape(&id), it.kind.word());
        let _ = write!(out, "<h{h}><a href=\"#{}\">{}</a></h{h}>", escape(&id), escape(&it.name));
        for b in &it.badges {
            let _ = write!(out, "<span class=\"badge\">{b}</span>");
        }
        if !it.public {
            out.push_str("<span class=\"badge private\">private</span>");
        }
        out.push_str(&self.src_link(p, it.line));
        out.push_str("</div>\n");
        let _ = write!(out, "<pre class=\"sig\"><code>{}</code></pre>\n", self.sig(here, &it.sig));
        out.push_str(&self.doc_div(here, m, &it.doc, h + 1));
        // A function's view parameters (milestone V-a), apart.
        let (views, members): (Vec<&Member>, Vec<&Member>) = it.members.iter().partition(|mb| matches!(it.kind, Kind::Fn | Kind::Method) && mb.id.contains(".view."));
        // (A function's store effect, milestone LT1+, T4: a line of its own.)
        let (stores, members): (Vec<&Member>, Vec<&Member>) = members.into_iter().partition(|mb| matches!(it.kind, Kind::Fn | Kind::Method) && mb.id.ends_with(".stores"));
        for mb in &stores {
            let mid = self.id(Some(p), &mb.id);
            let _ = write!(out, "<p class=\"members-head\" id=\"{}\">Stores</p>\n<p>{}</p>\n", escape(&mid), self.sig(here, &mb.sig));
        }
        if !members.is_empty() {
            let what = match it.kind {
                Kind::Enum => "Variants",
                Kind::Trait => "Methods and implementations",
                // A function's closure parameters (milestone J).
                Kind::Fn | Kind::Method => "Closure parameters",
                _ => "Fields",
            };
            let _ = write!(out, "<p class=\"members-head\">{what}</p>\n<dl class=\"members\">\n");
            for mb in &members {
                let mid = self.id(Some(p), &mb.id);
                let _ = write!(out, "<dt id=\"{}\"><a class=\"anchor\" href=\"#{}\">#</a><code>{}</code>{}</dt>\n", escape(&mid), escape(&mid), self.sig(here, &mb.sig), self.src_link(mb.at.unwrap_or(p), mb.line));
                if !mb.doc.text.trim().is_empty() {
                    let _ = write!(out, "<dd>{}</dd>\n", self.md(here, m, &mb.doc.text, h + 1));
                }
            }
            out.push_str("</dl>\n");
        }
        if !views.is_empty() {
            out.push_str("<p class=\"members-head\">View parameters</p>\n<dl class=\"members\">\n");
            for mb in &views {
                let mid = self.id(Some(p), &mb.id);
                let _ = write!(out, "<dt id=\"{}\"><a class=\"anchor\" href=\"#{}\">#</a><code>{}</code>{}</dt>\n", escape(&mid), escape(&mid), self.sig(here, &mb.sig), self.src_link(mb.at.unwrap_or(p), mb.line));
            }
            out.push_str("</dl>\n");
        }
        // A type's `impl`s and derives (milestone W's review, T12).
        if !it.impls.is_empty() {
            out.push_str("<p class=\"members-head\">Trait implementations</p>\n<dl class=\"members\">\n");
            for mb in &it.impls {
                let mid = self.id(Some(p), &mb.id);
                let _ = write!(out, "<dt id=\"{}\"><a class=\"anchor\" href=\"#{}\">#</a><code>{}</code>{}</dt>\n", escape(&mid), escape(&mid), self.sig(here, &mb.sig), self.src_link(mb.at.unwrap_or(p), mb.line));
            }
            out.push_str("</dl>\n");
        }
        // What it has without an `impl` (milestone X).
        if !it.auto.is_empty() {
            let _ = write!(out, "<p class=\"members-head\">Automatic</p>\n<p class=\"automatic\"><code>{}</code></p>\n", self.sig(here, &it.auto));
        }
        if !it.methods.is_empty() {
            // (Inherent constants first, milestone I.)
            let what = if it.methods.iter().any(|m| m.kind == Kind::Const) { "Constants, methods and associated functions" } else { "Methods and associated functions" };
            let _ = write!(out, "<p class=\"members-head\">{what}</p>\n<div class=\"methods\">\n");
            for mt in &it.methods {
                out.push_str(&self.item(p, mt, (h + 1).min(6)));
            }
            out.push_str("</div>\n");
        }
        out.push_str("</section>\n");
        out
    }

    fn doc_div(&self, here: Here, m: Option<usize>, d: &Doc, h1: usize) -> String {
        if d.text.trim().is_empty() {
            return "<div class=\"doc nodoc\"><p>No documentation.</p></div>\n".to_string();
        }
        format!("<div class=\"doc\">\n{}</div>\n", self.md(here, m, &d.text, h1))
    }

    /// The groups of a page's items, in order: (id, title, items).
    fn groups<'b>(&self, page: &'b Page) -> Vec<(&'static str, &'static str, Vec<&'b Item>)> {
        let mut out = Vec::new();
        for (k, id, title) in [
            (Kind::Const, "section.constants", "Constants"),
            (Kind::Var, "section.variables", "Variables"),
            (Kind::Struct, "section.structs", "Structs"),
            (Kind::Union, "section.unions", "Unions"),
            (Kind::Enum, "section.enums", "Enums"),
            (Kind::Trait, "section.traits", "Traits"),
            (Kind::Fn, "section.functions", "Functions"),
        ] {
            let items: Vec<&Item> = page.items.iter().filter(|i| i.kind == k).collect();
            if !items.is_empty() {
                out.push((id, title, items));
            }
        }
        out
    }

    /// A module page's content. `h`: its title's level.
    fn module_body(&self, p: usize, h: usize) -> String {
        let page = &self.set.pages[p];
        let here = if self.frag { Here::Index } else { Here::Page(p) };
        let mut out = String::new();
        let what = if page.program {
            "program"
        } else if page.builtin {
            "built-in library"
        } else {
            "module"
        };
        let _ = write!(out, "<p class=\"eyebrow\">{what} · <code>{}</code>", escape(&page.path));
        if let Some(h) = self.src_href(p, 1) {
            let _ = write!(out, " · <a href=\"{}\">source</a>", escape(&h));
        }
        out.push_str("</p>\n");
        let title = if page.program { escape(&page.name) } else { format!("<code>use {};</code>", escape(&page.name)) };
        let _ = write!(out, "<h{h} class=\"title\">{title}</h{h}>\n");
        if !page.intro.text.trim().is_empty() {
            let _ = write!(out, "<div class=\"doc intro\">\n{}</div>\n", self.md(here, Some(page.m), &page.intro.text, h + 1));
        }
        if page.hidden > 0 && !self.set.private && !page.builtin {
            let s = if page.hidden == 1 { "item that isn't" } else { "items that aren't" };
            let _ = write!(out, "<p class=\"note\">{} {s} <code>pub</code> left out (<code>klc doc --private</code> shows them).</p>\n", page.hidden);
        }
        for (id, title, items) in self.groups(page) {
            let _ = write!(out, "<h{} class=\"group\" id=\"{}\">{title}</h{}>\n", h + 1, escape(&self.id(Some(p), id)), h + 1);
            for it in items {
                out.push_str(&self.item(p, it, h + 2));
            }
        }
        if !page.devices.is_empty() {
            out.push_str(&self.devices(p, h + 1));
        }
        out
    }

    /// A page's devices: a summary, what the attributes mean, then each
    /// device's registers.
    fn devices(&self, p: usize, h: usize) -> String {
        let page = &self.set.pages[p];
        let here = if self.frag { Here::Index } else { Here::Page(p) };
        let mut out = String::new();
        let _ = write!(out, "<h{h} class=\"group\" id=\"{}\">Devices</h{h}>\n", escape(&self.id(Some(p), "section.devices")));
        out.push_str("<p>Devices are global: a program that uses this module writes <code>Dev.reg</code> and <code>Dev.reg.field</code> in any module. A register is 64 bits wide in the map; its value type is the declared width.</p>\n");
        if page.devices.len() > 1 {
            out.push_str("<div class=\"tablewrap\"><table class=\"regs\"><thead><tr><th>Device</th><th>Base</th><th>Registers</th><th>For Linux programs</th><th>Interrupts</th></tr></thead><tbody>\n");
            for d in &page.devices {
                let linux = d.regs.iter().filter(|r| r.attrs.iter().any(|a| a == "linux")).count();
                let irqs: Vec<String> = d.irqs.iter().map(|q| format!("<code>{}</code>", escape(&q.name))).collect();
                let _ = write!(
                    out,
                    "<tr><td><a href=\"#{}\"><code>{}</code></a></td><td><code>{}</code></td><td>{}</td><td>{}</td><td>{}</td></tr>\n",
                    escape(&self.id(Some(p), &d.id)),
                    escape(&d.name),
                    addr(d.base),
                    d.regs.len(),
                    if linux == d.regs.len() { "all".to_string() } else if linux == 0 { "none".to_string() } else { format!("{linux} of {}", d.regs.len()) },
                    irqs.join(", ")
                );
            }
            out.push_str("</tbody></table></div>\n");
        }
        let used = |a: &str| page.devices.iter().any(|d| d.regs.iter().any(|r| r.attrs.iter().any(|x| x == a)));
        let legend: Vec<(&str, &str)> = [
            ("linux", "the klausscpu-mmio driver allows it, so programs on the board's Linux (klausscpu-linux) may use it; bare-metal programs may use every register"),
            ("waitable", "the driver can wait for it to change in the kernel (`wait change` under Linux)"),
            ("consuming", "a read has a side effect (it pops a FIFO), so klc reads it once per use"),
            ("trigger", "any write acts and the value is ignored: write it with `.trigger()`"),
            ("shadowed", "klc keeps a copy of the value written, so writing a field doesn't read the register"),
        ]
        .into_iter()
        .filter(|(a, _)| used(a))
        .collect();
        out.push_str("<p class=\"legend\"><strong>Access</strong>: <code>R</code> read only, <code>W</code> write only, <code>RW</code> both, with the value's width (<code>W u16, R u32</code> when writes and reads differ).");
        for (a, m) in &legend {
            let _ = write!(out, " <strong><code>{a}</code></strong>: {}.", markdown::inline(m, &|_| None));
        }
        out.push_str("</p>\n");
        let note_head = if page.builtin && page.name == "board" { "In the map" } else { "Comment" };
        for d in &page.devices {
            out.push_str(&self.device(p, d, here, h + 1, note_head));
        }
        out
    }

    fn device(&self, p: usize, d: &Device, here: Here, h: usize, note_head: &str) -> String {
        let m = Some(self.set.pages[p].m);
        let id = self.id(Some(p), &d.id);
        let mut out = String::new();
        let _ = write!(out, "<section class=\"item device\" id=\"{}\">\n<div class=\"item-head\"><span class=\"kind\">device</span>", escape(&id));
        let _ = write!(out, "<h{h}><a href=\"#{}\">{}</a></h{h}><span class=\"addr\">at <code>{}</code></span>{}</div>\n", escape(&id), escape(&d.name), addr(d.base), self.src_link(p, d.line));
        if !d.doc.text.trim().is_empty() {
            let _ = write!(out, "<div class=\"doc\">\n{}</div>\n", self.md(here, m, &d.doc.text, h + 1));
        }
        if !d.regs.is_empty() {
            let notes = d.regs.iter().any(|r| r.note.is_some());
            out.push_str("<div class=\"tablewrap\"><table class=\"regs\"><thead><tr><th>Register</th><th>Offset</th><th>Address</th><th>Access</th><th>Fields</th><th>Attributes</th>");
            if notes {
                let _ = write!(out, "<th>{note_head}</th>");
            }
            out.push_str("</tr></thead><tbody>\n");
            for r in &d.regs {
                let rid = self.id(Some(p), &r.id);
                let mut fields = String::new();
                for f in &r.fields {
                    let ty = f.ty.as_ref().map_or(String::new(), |t| format!(" as {}", escape(t)));
                    let what = if f.bits.contains("..") { "bits" } else { "bit" };
                    let _ = write!(fields, "<span class=\"fld\"><code>{}</code> {what}&nbsp;{}{ty}</span> ", escape(&f.name), escape(&f.bits));
                }
                let doc = if r.doc.text.trim().is_empty() { String::new() } else { format!("<div class=\"regdoc\">{}</div>", self.md(here, m, &r.doc.text, h + 1)) };
                let attrs: Vec<String> = r.attrs.iter().map(|a| format!("<code>{}</code>", escape(a))).collect();
                let _ = write!(
                    out,
                    "<tr id=\"{}\"><td><a class=\"anchor\" href=\"#{}\">#</a><code>{}.{}</code>{doc}</td><td><code>0x{:02X}</code></td><td><code>{}</code></td><td><code>{}</code></td><td>{fields}</td><td>{}</td>",
                    escape(&rid),
                    escape(&rid),
                    escape(&d.name),
                    escape(&r.name),
                    r.offset,
                    addr(d.base + r.offset),
                    escape(&r.modes),
                    attrs.join(" ")
                );
                if notes {
                    let _ = write!(out, "<td>{}</td>", r.note.as_deref().map(escape).unwrap_or_default());
                }
                out.push_str("</tr>\n");
            }
            out.push_str("</tbody></table></div>\n");
        }
        if !d.irqs.is_empty() {
            out.push_str("<div class=\"tablewrap\"><table class=\"regs irqs\"><thead><tr><th>Interrupt</th><th>Source</th><th>Acknowledged by</th></tr></thead><tbody>\n");
            for q in &d.irqs {
                let qid = self.id(Some(p), &q.id);
                let ack = q.ack.as_ref().map_or("—".to_string(), |a| format!("<code>{}</code> (written when the handler starts)", escape(a)));
                let _ = write!(out, "<tr id=\"{}\"><td><code>interrupt {}.{}</code></td><td>{}</td><td>{ack}</td></tr>\n", escape(&qid), escape(&d.name), escape(&q.name), q.source);
            }
            out.push_str("</tbody></table></div>\n");
        }
        if !d.skipped.is_empty() {
            out.push_str("<p class=\"note\">Not generated: ");
            let s: Vec<String> = d.skipped.iter().map(|x| escape(x)).collect();
            out.push_str(&s.join("; "));
            out.push_str(".</p>\n");
        }
        out.push_str("</section>\n");
        out
    }

    /// The borrowing iterators' types in a built-in's signature, linked to
    /// their structs on the `iter` page when the site has it (milestone
    /// LT3b, D1, LD461): `xs.iter() -> iter.Iter<T>`.
    fn iter_links(&self, sig: String) -> String {
        let Some(page) = self.set.pages.iter().find(|p| p.file == "iter.html").filter(|_| !self.frag) else { return sig };
        let mut out = sig;
        for n in crate::jlib::V_TYPES {
            let plain = format!("iter.<span class=\"tok-dev\">{n}</span>");
            // (Only to an item the page has: a program's site has the
            // views region's structs only when it names one.)
            if out.contains(&plain) && page.items.iter().any(|it| it.id == format!("struct.{n}")) {
                out = out.replace(&plain, &format!("<a href=\"iter.html#struct.{n}\">{plain}</a>"));
            }
        }
        out
    }

    /// The built-ins' content.
    fn builtins_body(&self, h: usize) -> String {
        let here = if self.frag { Here::Index } else { Here::Builtins };
        let mut out = String::new();
        out.push_str("<p class=\"eyebrow\">built into the language · no <code>use</code> needed</p>\n");
        let _ = write!(out, "<h{h} class=\"title\">Built-ins</h{h}>\n");
        out.push_str("<div class=\"doc intro\"><p>The functions, methods, operations and types every Kl program has: printing and assertions, memory, <code>Option</code> and <code>Result</code>, strings and arrays. The guide's reference chapter (21) summarises them too.</p></div>\n");
        for (gid, title, intro) in GROUPS {
            let _ = write!(out, "<h{} class=\"group\" id=\"{}\">{}</h{}>\n", h + 1, escape(&self.id(None, &format!("section.{gid}"))), escape(title), h + 1);
            let _ = write!(out, "<div class=\"doc\">{}</div>\n", self.md(here, None, intro, h + 2));
            for b in BUILTINS.iter().filter(|b| b.group == *gid) {
                let id = self.id(None, b.id);
                let name = b.names.first().copied().unwrap_or(b.sig.lines().next().unwrap_or(""));
                let _ = write!(out, "<section class=\"item\" id=\"{}\">\n<div class=\"item-head\"><span class=\"kind\">{}</span>", escape(&id), builtin_kind(b.id));
                let _ = write!(out, "<h{}><a href=\"#{}\">{}</a></h{}></div>\n", h + 2, escape(&id), escape(name), h + 2);
                let _ = write!(out, "<pre class=\"sig\"><code>{}</code></pre>\n", self.iter_links(markdown::highlight(b.sig)));
                let _ = write!(out, "<div class=\"doc\">\n{}</div>\n", self.md(here, None, b.doc, h + 3));
                out.push_str(&self.prelude_trait(here, b, h + 3));
                out.push_str("</section>\n");
            }
        }
        out
    }
}

impl R<'_> {
    /// One of the prelude's traits as lib/prelude.kl declares it, under its
    /// entry (milestone W's review, T12): what an `impl` of it writes.
    fn prelude_trait(&self, here: Here, b: &Builtin, h: usize) -> String {
        let Some(name) = b.id.strip_prefix("bound.") else { return String::new() };
        let Some((decl, methods)) = crate::doc_builtins::prelude_trait(name) else { return String::new() };
        let mut out = String::new();
        out.push_str("<p class=\"members-head\">The trait (lib/prelude.kl)</p>\n");
        let _ = write!(out, "<pre class=\"sig\"><code>{}</code></pre>\n", markdown::highlight(&decl));
        if methods.is_empty() {
            return out;
        }
        let required: Vec<String> = methods.iter().filter(|m| !m.provided).map(|m| format!("`{}`", m.name)).collect();
        let provided: Vec<String> = methods.iter().filter(|m| m.provided).map(|m| format!("`{}`", m.name)).collect();
        let list = |v: &[String]| match v {
            [] => String::new(),
            [a] => a.clone(),
            [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
        };
        // The `Fn` traits (milestone J): held by rule, never implemented.
        if matches!(name, "Fn" | "FnMut" | "FnOnce") {
            let how = "Closures and function values have it by rule; no `impl` of it can be written, and its method isn't called by name: `f(x)` calls.";
            let _ = write!(out, "<div class=\"doc\">{}</div>\n", self.md(here, None, how, h));
            return out;
        }
        let mut how = format!("`impl {name} for T {{ ... }}` writes {}", list(&required));
        if !provided.is_empty() {
            how.push_str(&format!("; {} {} provided, and an `impl` may write {} too", list(&provided), if provided.len() == 1 { "is" } else { "are" }, if provided.len() == 1 { "it" } else { "them" }));
        }
        how.push('.');
        if decl.contains("cmp.") {
            how.push_str(" `cmp.Ordering` is lib/cmp.kl's: a file that writes it has `use cmp;`.");
        }
        let _ = write!(out, "<div class=\"doc\">{}</div>\n<dl class=\"members\">\n", self.md(here, None, &how, h));
        for m in &methods {
            let mid = self.id(None, &format!("{}.{}", b.id, m.name));
            let _ = write!(out, "<dt id=\"{}\"><a class=\"anchor\" href=\"#{}\">#</a><code>{}</code> <span class=\"badge\">{}</span></dt>\n", escape(&mid), escape(&mid), markdown::highlight(&m.sig), if m.provided { "provided" } else { "required" });
            if !m.doc.trim().is_empty() {
                let _ = write!(out, "<dd>{}</dd>\n", self.md(here, None, &m.doc, h));
            }
        }
        out.push_str("</dl>\n");
        out
    }
}

fn builtin_kind(id: &str) -> &'static str {
    if matches!(id, "bound.Fn" | "bound.FnMut" | "bound.FnOnce") {
        return "trait";
    }
    match id.split('.').next().unwrap_or("") {
        "fn" => "function",
        "method" => "method",
        "type" => "type",
        "variant" => "variant",
        "field" => "field",
        _ => "operation",
    }
}

// ---- the site ------------------------------------------------------------------

/// One search entry: name, kind, where, link (from the site's root),
/// summary.
type Entry = (String, &'static str, String, String, String);

fn search_index(set: &Set) -> Vec<Entry> {
    let mut out = Vec::new();
    for page in &set.pages {
        let summary = markdown::summary(&page.intro.text);
        out.push((page.name.clone(), if page.program { "program" } else { "module" }, page.path.clone(), page.file.clone(), summary));
        for it in &page.items {
            out.push((it.full.clone(), it.kind.word(), page.name.clone(), format!("{}#{}", page.file, it.id), markdown::summary(&it.doc.text)));
            for m in &it.methods {
                out.push((m.full.clone(), m.kind.word(), page.name.clone(), format!("{}#{}", page.file, m.id), markdown::summary(&m.doc.text)));
            }
            for m in &it.members {
                let kind = match it.kind {
                    Kind::Enum => "variant",
                    Kind::Trait if m.id.starts_with("impl.") => "implementation",
                    Kind::Trait => "method",
                    _ => "field",
                };
                let name = if kind == "implementation" { m.name.clone() } else { format!("{}.{}", it.full, m.name) };
                out.push((name, kind, page.name.clone(), format!("{}#{}", page.file, m.id), markdown::summary(&m.doc.text)));
            }
        }
        for d in &page.devices {
            out.push((d.name.clone(), "device", page.name.clone(), format!("{}#{}", page.file, d.id), format!("at {}", addr(d.base))));
            for r in &d.regs {
                let what = format!("{} at {}{}", r.modes, addr(d.base + r.offset), r.note.as_ref().map_or(String::new(), |n| format!(" ({n})")));
                out.push((format!("{}.{}", d.name, r.name), "register", page.name.clone(), format!("{}#{}", page.file, r.id), what));
            }
        }
    }
    for b in BUILTINS {
        // Under its first name, or its signature's first line (`xs[i]`).
        let n = b.names.first().copied().unwrap_or(b.sig.lines().next().unwrap_or(b.id));
        out.push((n.to_string(), builtin_kind(b.id), "built-ins".into(), format!("builtins.html#{}", b.id), markdown::summary(b.doc)));
        // The prelude's traits' methods (milestone W's review, T12).
        if let Some(t) = b.id.strip_prefix("bound.")
            && let Some((_, methods)) = crate::doc_builtins::prelude_trait(t)
        {
            for m in methods {
                let what = if m.doc.trim().is_empty() { format!("{} method of `{t}`", if m.provided { "a provided" } else { "the required" }) } else { markdown::summary(&m.doc) };
                out.push((format!("{t}.{}", m.name), "method", "built-ins".into(), format!("builtins.html#{}.{}", b.id, m.name), what));
            }
        }
    }
    out
}

/// The sidebar of a module page: its items by group.
fn module_nav(r: &R, p: usize) -> String {
    let page = &r.set.pages[p];
    let mut out = String::new();
    let _ = write!(out, "<p class=\"navtitle\"><code>{}</code></p>\n<ol class=\"navlist\">\n", escape(&page.name));
    for (id, title, items) in r.groups(page) {
        let _ = write!(out, "<li class=\"navgroup\"><a href=\"#{id}\">{title}</a></li>\n");
        for it in items {
            let _ = write!(out, "<li><a href=\"#{}\">{}</a></li>\n", escape(&it.id), escape(&it.name));
            for m in &it.methods {
                let _ = write!(out, "<li class=\"sub\"><a href=\"#{}\">.{}</a></li>\n", escape(&m.id), escape(&m.name));
            }
        }
    }
    if !page.devices.is_empty() {
        out.push_str("<li class=\"navgroup\"><a href=\"#section.devices\">Devices</a></li>\n");
        for d in &page.devices {
            let _ = write!(out, "<li><a href=\"#{}\">{}</a></li>\n", escape(&d.id), escape(&d.name));
        }
    }
    out.push_str("</ol>\n");
    out
}

/// The sidebar's list of every page.
fn pages_nav(set: &Set, current: Option<&str>) -> String {
    let mut out = String::from("<p class=\"navtitle\">Pages</p>\n<ol class=\"navlist\">\n");
    let mut li = |file: &str, label: &str| {
        let cur = if current == Some(file) { " class=\"current\"" } else { "" };
        let _ = write!(out, "<li><a{cur} href=\"{}\">{label}</a></li>\n", escape(file));
    };
    li("index.html", "Index");
    for p in &set.pages {
        li(&p.file, &format!("<code>{}</code>", escape(&p.name)));
    }
    li("builtins.html", "Built-ins");
    out.push_str("</ol>\n");
    out
}

fn document(title: &str, sub: &str, nav: &str, content: &str, index: &str) -> String {
    let logo = format!("data:image/png;base64,{}", base64(LOGO));
    // One pass over the template: what is put in is never read again for
    // placeholders (a doc comment may say `{{CONTENT}}`).
    let mut out = String::with_capacity(PAGE.len() + content.len() + index.len() + 2 * logo.len() + 2 * nav.len() + 16384);
    let mut rest = PAGE;
    while let Some(k) = rest.find("{{") {
        out.push_str(&rest[..k]);
        let end = rest[k..].find("}}").map_or(rest.len(), |e| k + e + 2);
        match &rest[k..end] {
            "{{TITLE}}" => out.push_str(&escape(title)),
            "{{CSS}}" => {
                out.push_str(BASE_CSS);
                out.push_str(DOC_CSS);
            }
            "{{LOGO}}" => out.push_str(&logo),
            "{{SUB}}" => out.push_str(&escape(sub)),
            "{{NAV}}" => out.push_str(nav),
            "{{INDEX}}" => out.push_str(index),
            "{{SCRIPT}}" => out.push_str(SCRIPT),
            "{{CONTENT}}" => out.push_str(content),
            other => out.push_str(other),
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// Every file of the site: (name, HTML).
pub fn site(set: &Set) -> Vec<(String, String)> {
    let r = R { set, frag: false, source_url: None };
    let idx: Vec<String> = search_index(set)
        .into_iter()
        .map(|(n, k, w, h, s)| format!("[{},{},{},{},{}]", js_str(&n), js_str(k), js_str(&w), js_str(&h), js_str(&s)))
        .collect();
    let index = format!("[{}]", idx.join(",\n"));
    let sub = if set.lib { "klc's libraries" } else { "reference" };
    let mut out = Vec::new();

    // The index.
    let mut c = String::new();
    let title = if set.lib { "Kl libraries".to_string() } else { set.pages.first().map_or("Kl documentation".into(), |p| format!("{}: documentation", p.name)) };
    let _ = write!(c, "<p class=\"eyebrow\">klc doc</p>\n<h1 class=\"title\">{}</h1>\n", escape(&title));
    if set.lib {
        c.push_str("<div class=\"doc intro\"><p>The libraries built into klc: a program brings one in with <code>use NAME;</code> and writes its items as <code>NAME.item</code>. The built-ins need no <code>use</code>. Search with the box above (press <kbd>/</kbd>).</p></div>\n");
    } else {
        c.push_str("<div class=\"doc intro\"><p>The program's modules, and the libraries of klc it uses. Search with the box above (press <kbd>/</kbd>).</p></div>\n");
    }
    c.push_str("<ul class=\"cards\">\n");
    for p in &set.pages {
        let what = if p.program {
            "program"
        } else if p.builtin {
            "library"
        } else {
            "module"
        };
        let n = p.items.len() + p.items.iter().map(|i| i.methods.len()).sum::<usize>();
        let count = if p.devices.is_empty() { format!("{n} items") } else { format!("{} devices", p.devices.len()) };
        let _ = write!(
            c,
            "<li><a href=\"{}\"><code>{}</code></a> <span class=\"kind\">{what}</span> <span class=\"path\">{} · {count}</span><p>{}</p></li>\n",
            escape(&p.file),
            escape(&p.name),
            escape(&p.path),
            escape(&markdown::summary(&p.intro.text))
        );
    }
    c.push_str("<li><a href=\"builtins.html\">Built-ins</a> <span class=\"kind\">language</span><p>print, format, assert, alloc, free, append; Option and Result; strings, slices and arrays; the types.</p></li>\n</ul>\n");
    out.push(("index.html".to_string(), document(&title, sub, &pages_nav(set, Some("index.html")), &c, &index)));

    // A page per module, and its source.
    for (p, page) in set.pages.iter().enumerate() {
        let nav = module_nav(&r, p) + &pages_nav(set, Some(&page.file));
        out.push((page.file.clone(), document(&format!("{} (Kl)", page.name), sub, &nav, &r.module_body(p, 1), &index)));
        let mut s = String::new();
        let _ = write!(s, "<p class=\"eyebrow\">source · <a href=\"{}\">{}</a></p>\n<h1 class=\"title\"><code>{}</code></h1>\n<pre class=\"srcfile\"><code>", escape(&page.file), escape(&page.name), escape(&page.path));
        for (k, l) in markdown::highlight_lines(&page.text).iter().enumerate() {
            let n = k + 1;
            let _ = write!(s, "<span class=\"line\" id=\"L{n}\"><a class=\"ln\" href=\"#L{n}\">{n}</a>{l}</span>\n");
        }
        s.push_str("</code></pre>\n");
        out.push((page.src_file.clone(), document(&format!("{} (source)", page.path), sub, &pages_nav(set, None), &s, &index)));
    }

    // The built-ins.
    let mut nav = String::from("<p class=\"navtitle\">Built-ins</p>\n<ol class=\"navlist\">\n");
    for (gid, title, _) in GROUPS {
        let _ = write!(nav, "<li class=\"navgroup\"><a href=\"#section.{gid}\">{}</a></li>\n", escape(title));
        for b in BUILTINS.iter().filter(|b| b.group == *gid) {
            let name = b.names.first().copied().unwrap_or(b.sig.lines().next().unwrap_or(""));
            let _ = write!(nav, "<li><a href=\"#{}\">{}</a></li>\n", b.id, escape(name));
        }
    }
    nav.push_str("</ol>\n");
    nav.push_str(&pages_nav(set, Some("builtins.html")));
    out.push(("builtins.html".to_string(), document("Built-ins (Kl)", sub, &nav, &r.builtins_body(1), &index)));
    out
}

/// One fragment: a contents list, each module, the built-ins (for the
/// guide's appendix). Its anchors start with `kldoc-`.
pub fn fragment(set: &Set, source_url: Option<&str>) -> String {
    let r = R { set, frag: true, source_url };
    let mut out = String::new();
    let _ = write!(out, "<div class=\"kldoc\">\n<style>{DOC_CSS}</style>\n");
    out.push_str("<nav class=\"toc\"><ul>\n");
    for (p, page) in set.pages.iter().enumerate() {
        let _ = write!(
            out,
            "<li><a href=\"#{}\"><code>{}</code></a>: {}</li>\n",
            escape(&r.id(Some(p), "top")),
            escape(&page.name),
            escape(&markdown::summary(&page.intro.text))
        );
    }
    let _ = write!(out, "<li><a href=\"#{}\">Built-ins</a>: printing, assertions, memory, Option and Result, strings, the types.</li>\n</ul></nav>\n", r.id(None, "top"));
    for (p, _) in set.pages.iter().enumerate() {
        let _ = write!(out, "<section class=\"module\" id=\"{}\">\n{}</section>\n", escape(&r.id(Some(p), "top")), r.module_body(p, 2));
    }
    let _ = write!(out, "<section class=\"module\" id=\"{}\">\n{}</section>\n", r.id(None, "top"), r.builtins_body(2));
    out.push_str("</div>\n");
    out
}

const PAGE: &str = r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{{TITLE}}</title>
<style>{{CSS}}
.logo { display: inline-block; background: url({{LOGO}}) center / contain no-repeat; }</style>
</head>
<body class="kldoc">
<div class="wrap">
  <aside class="rail" aria-label="Contents">
    <p class="brand"><a href="index.html"><span class="logo" role="img" aria-label="Kl"></span><span>K<b>l</b> docs</span></a></p>
    <p class="sub">{{SUB}}</p>
    <nav>{{NAV}}</nav>
  </aside>
  <main>
    <div class="topbar"><input id="kldoc-search" type="search" placeholder="Search items (press /)" aria-label="Search the documentation" autocomplete="off" spellcheck="false"></div>
    <div id="kldoc-results" hidden></div>
    <details class="mobilenav"><summary><span class="logo" aria-hidden="true"></span>Contents</summary><nav>{{NAV}}</nav></details>
{{CONTENT}}
  </main>
</div>
<script>
var KLDOC_INDEX = {{INDEX}};
{{SCRIPT}}
</script>
</body>
</html>
"#;

const SCRIPT: &str = r#"(function () {
  var input = document.getElementById("kldoc-search"), box = document.getElementById("kldoc-results");
  if (!input || !box) return;
  function esc(s) { return s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;"); }
  function run() {
    var q = input.value.trim().toLowerCase();
    if (!q) { box.hidden = true; box.innerHTML = ""; return; }
    var hits = [];
    KLDOC_INDEX.forEach(function (e) {
      var n = e[0].toLowerCase(), last = n.slice(n.lastIndexOf(".") + 1), s = -1;
      if (last === q || n === q) s = 0;
      else if (last.indexOf(q) === 0) s = 1;
      else if (n.indexOf(q) === 0) s = 2;
      else if (n.indexOf(q) >= 0) s = 3;
      else if (e[4].toLowerCase().indexOf(q) >= 0) s = 5;
      if (s >= 0) hits.push([s, e]);
    });
    hits.sort(function (a, b) { return a[0] - b[0] || a[1][0].length - b[1][0].length || (a[1][0] < b[1][0] ? -1 : 1); });
    var html = '<p class="count">' + (hits.length ? hits.length + (hits.length === 1 ? " match" : " matches") : "Nothing matches") + "</p>";
    if (hits.length) {
      html += "<ul>" + hits.slice(0, 60).map(function (h) {
        var e = h[1];
        return '<li><a href="' + esc(e[3]) + '"><code>' + esc(e[0]) + '</code></a> <span class="kind">' + esc(e[1]) + "</span> " + esc(e[4]) + "</li>";
      }).join("") + "</ul>";
    }
    box.innerHTML = html;
    box.hidden = false;
  }
  input.addEventListener("input", run);
  input.addEventListener("keydown", function (ev) {
    if (ev.key === "Enter") { var a = box.querySelector("a"); if (a) window.location.href = a.getAttribute("href"); }
    else if (ev.key === "Escape") { input.value = ""; run(); }
  });
  document.addEventListener("keydown", function (ev) {
    if (ev.key === "/" && document.activeElement !== input) { ev.preventDefault(); input.focus(); }
  });
  document.querySelectorAll(".mobilenav a").forEach(function (a) {
    a.addEventListener("click", function () { a.closest("details").open = false; });
  });
})();"#;

/// The guide's page's look (tools/build-guide-html.py), its fonts as local
/// stacks (no web fonts: the pages fetch nothing).
const BASE_CSS: &str = r#"
:root {
  --bg: #f6f7f8; --surface: #ffffff; --fg: #1b2129; --muted: #5d6874; --rule: #dde1e6;
  --accent: #c8321f; --accent-soft: #fbe7e3; --code-bg: #eef1f4; --code-fg: #1b2129;
  --ok: #1f7a4d; --ok-soft: #e2f3ea; --warn: #8a5a00; --warn-soft: #fbf0d9;
  --k-kw: #9a2c8a; --k-type: #1d5fa6; --k-num: #b4430f; --k-str: #2f7a2f; --k-com: #7b8590;
  --k-fn: #12608a; --k-attr: #7a5400; --k-dev: #0f6e6e;
  --f-display: "Space Grotesk", "Segoe UI", system-ui, sans-serif;
  --f-body: "Inter", system-ui, -apple-system, "Segoe UI", sans-serif;
  --f-mono: "JetBrains Mono", ui-monospace, "SFMono-Regular", Menlo, Consolas, monospace;
}
@media (prefers-color-scheme: dark) { :root:not([data-theme="light"]) {
  --bg: #13171c; --surface: #191e24; --fg: #e3e7ec; --muted: #9aa4af; --rule: #2a3139;
  --accent: #ff6a52; --accent-soft: #3a201b; --code-bg: #1d232a; --code-fg: #e3e7ec;
  --ok: #5fd09a; --ok-soft: #173327; --warn: #f0c060; --warn-soft: #33290f;
  --k-kw: #e38bd6; --k-type: #7fb4f0; --k-num: #ff9c6b; --k-str: #8fd48f; --k-com: #7d8792;
  --k-fn: #6cc3ef; --k-attr: #e6c26a; --k-dev: #5fd0cf; color-scheme: dark; } }
:root[data-theme="dark"] {
  --bg: #13171c; --surface: #191e24; --fg: #e3e7ec; --muted: #9aa4af; --rule: #2a3139;
  --accent: #ff6a52; --accent-soft: #3a201b; --code-bg: #1d232a; --code-fg: #e3e7ec;
  --ok: #5fd09a; --ok-soft: #173327; --warn: #f0c060; --warn-soft: #33290f;
  --k-kw: #e38bd6; --k-type: #7fb4f0; --k-num: #ff9c6b; --k-str: #8fd48f; --k-com: #7d8792;
  --k-fn: #6cc3ef; --k-attr: #e6c26a; --k-dev: #5fd0cf; color-scheme: dark; }
* { box-sizing: border-box; }
html { scroll-padding-top: 16px; }
body { background: var(--bg); color: var(--fg); font: 16px/1.65 var(--f-body); margin: 0;
  padding-left: max(16px, env(safe-area-inset-left, 0px)); padding-right: max(16px, env(safe-area-inset-right, 0px)); }
.wrap { display: grid; grid-template-columns: 250px minmax(0, 1fr); gap: 48px; max-width: 1180px; margin: 0 auto; padding-block: 32px 96px; }
.rail { position: sticky; top: 24px; align-self: start; max-height: calc(100vh - 48px); overflow-y: auto; }
.brand { font: 700 1.5rem/1.1 var(--f-display); letter-spacing: -0.01em; margin: 0 0 4px; }
.brand a { display: flex; align-items: center; gap: 8px; color: var(--fg); text-decoration: none; }
.brand .logo { width: 48px; height: 48px; margin-left: -6px; flex: none; }
.brand b { color: var(--accent); }
.sub { color: var(--muted); font-size: .85rem; margin: 0 0 20px; }
.navtitle { font: 600 .78rem/1.4 var(--f-display); text-transform: uppercase; letter-spacing: .05em; color: var(--muted); margin: 18px 0 6px; }
.navlist { list-style: none; margin: 0; padding: 0; display: grid; gap: 1px; }
.navlist li { margin: 0; }
.navlist a { display: block; padding: 3px 8px; border-radius: 6px; color: var(--fg); text-decoration: none; font-size: .88rem; line-height: 1.4; overflow-wrap: anywhere; }
.navlist a:hover { background: var(--code-bg); }
.navlist a.current { background: var(--accent-soft); }
.navlist .navgroup a { font-weight: 600; margin-top: 6px; }
.navlist .sub a { padding-left: 22px; font-family: var(--f-mono); font-size: .8rem; color: var(--muted); }
main { min-width: 0; max-width: 80ch; }
h1, h2, h3, h4 { font-family: var(--f-display); line-height: 1.2; text-wrap: balance; }
h1 { font-size: 2.1rem; font-weight: 700; letter-spacing: -0.015em; margin: 0 0 18px; }
h2 { font-size: 1.35rem; font-weight: 700; margin: 36px 0 10px; }
h3 { font-size: 1.08rem; font-weight: 600; margin: 26px 0 8px; }
p, ul, ol, table { margin: 0 0 14px; }
li { margin: 3px 0; }
a { color: var(--accent); text-underline-offset: 2px; }
a:focus-visible, input:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
code, kbd { font: .88em/1.5 var(--f-mono); background: var(--code-bg); color: var(--code-fg); padding: .08em .35em; border-radius: 4px; }
blockquote { margin: 16px 0; padding: 4px 16px; border-left: 3px solid var(--accent); color: var(--muted); }
.tok-kw { color: var(--k-kw); font-weight: 600; } .tok-type { color: var(--k-type); }
.tok-num { color: var(--k-num); } .tok-str { color: var(--k-str); } .tok-com { color: var(--k-com); font-style: italic; }
.tok-fn { color: var(--k-fn); } .tok-attr { color: var(--k-attr); } .tok-dev { color: var(--k-dev); } .tok-const { color: var(--k-num); }
.topbar { position: sticky; top: 0; z-index: 2; background: var(--bg); padding: 0 0 12px; }
#kldoc-search { width: 100%; font: 15px/1.4 var(--f-body); padding: 9px 12px; border: 1px solid var(--rule); border-radius: 8px; background: var(--surface); color: var(--fg); }
#kldoc-results { background: var(--surface); border: 1px solid var(--rule); border-radius: 8px; padding: 10px 14px; margin: 0 0 20px; }
#kldoc-results ul { list-style: none; padding: 0; margin: 0; }
#kldoc-results li { margin: 4px 0; font-size: .9rem; }
#kldoc-results .count { color: var(--muted); font-size: .8rem; margin: 0 0 6px; }
.mobilenav { display: none; }
pre.srcfile { background: var(--code-bg); border: 1px solid var(--rule); border-radius: 8px; padding: 12px 0; overflow-x: auto; font-size: .84rem; line-height: 1.55; }
pre.srcfile code { background: none; padding: 0; display: block; }
pre.srcfile .line { display: block; padding-right: 14px; }
pre.srcfile .line:target { background: var(--accent-soft); }
pre.srcfile .ln { display: inline-block; width: 4.2em; padding-right: 1em; text-align: right; color: var(--muted); text-decoration: none; user-select: none; }
ul.cards { list-style: none; padding: 0; display: grid; gap: 12px; }
ul.cards li { background: var(--surface); border: 1px solid var(--rule); border-radius: 8px; padding: 12px 16px; }
ul.cards li > a { font-weight: 600; font-size: 1.05rem; }
ul.cards p { margin: 6px 0 0; color: var(--fg); font-size: .93rem; }
ul.cards .path { color: var(--muted); font-size: .8rem; }
@media (max-width: 860px) {
  .wrap { grid-template-columns: minmax(0, 1fr); gap: 0; padding-block: 20px 64px; }
  .rail { display: none; }
  .mobilenav { display: block; margin-bottom: 24px; }
  .mobilenav summary { font: 600 1rem var(--f-display); cursor: pointer; padding: 10px 12px; background: var(--surface); border: 1px solid var(--rule); border-radius: 8px; }
  .mobilenav summary .logo { width: 26px; height: 26px; vertical-align: middle; margin: -4px 6px -2px 0; }
  h1 { font-size: 1.7rem; }
}
@media (prefers-reduced-motion: no-preference) { html { scroll-behavior: smooth; } }
"#;

/// The documentation's own classes (also in the guide's appendix, so all
/// under `.kldoc`; colours from the guide's variables).
const DOC_CSS: &str = r#"
.kldoc .eyebrow { font: 600 .78rem/1.4 var(--f-mono); color: var(--muted); margin: 0 0 4px; }
.kldoc .title code { font-size: .9em; background: none; padding: 0; }
.kldoc .group { border-bottom: 2px solid var(--rule); padding-bottom: 6px; }
.kldoc .item { border-top: 1px solid var(--rule); padding-top: 12px; margin-top: 24px; scroll-margin-top: 64px; }
.kldoc .methods { margin-left: 18px; }
.kldoc .methods .item { border-top-style: dashed; margin-top: 16px; }
.kldoc .item-head { display: flex; align-items: baseline; flex-wrap: wrap; gap: 4px 10px; }
.kldoc .item-head h2, .kldoc .item-head h3, .kldoc .item-head h4, .kldoc .item-head h5, .kldoc .item-head h6 { margin: 0; font: 600 1.02rem/1.3 var(--f-mono); }
.kldoc .item-head h2 a, .kldoc .item-head h3 a, .kldoc .item-head h4 a, .kldoc .item-head h5 a, .kldoc .item-head h6 a { color: var(--fg); text-decoration: none; }
.kldoc .kind { font: 600 .68rem/1.6 var(--f-mono); text-transform: uppercase; letter-spacing: .05em; color: var(--muted); }
.kldoc .badge { font: 600 .68rem/1.6 var(--f-mono); padding: 0 7px; border-radius: 999px; background: var(--accent-soft); color: var(--accent); }
.kldoc .badge.private { background: var(--warn-soft); color: var(--warn); }
.kldoc .src { margin-left: auto; font-size: .8rem; color: var(--muted); }
.kldoc .addr { font-size: .85rem; color: var(--muted); }
.kldoc pre.sig { margin: 8px 0 10px; padding: 10px 14px; background: var(--code-bg); border-radius: 8px; border-left: 3px solid var(--accent); overflow-x: auto; font: .86rem/1.55 var(--f-mono); }
.kldoc pre.sig code { background: none; padding: 0; font-size: inherit; }
.kldoc pre.sig a { color: inherit; text-decoration: underline dotted; text-underline-offset: 3px; }
.kldoc pre.code { margin: 12px 0; padding: 12px 14px; background: var(--code-bg); border: 1px solid var(--rule); border-radius: 8px; overflow-x: auto; }
.kldoc pre.code code { background: none; padding: 0; font-size: .86rem; line-height: 1.55; }
.kldoc .doc > :last-child { margin-bottom: 0; }
.kldoc .doc code, .kldoc dd code, .kldoc .regdoc code, .kldoc .toc code { padding: .02em .12em; }
.kldoc .nodoc p { color: var(--muted); font-style: italic; font-size: .9rem; }
.kldoc .members-head { font: 600 .78rem/1.4 var(--f-display); text-transform: uppercase; letter-spacing: .05em; color: var(--muted); margin: 14px 0 4px; }
.kldoc dl.members { margin: 0 0 8px; }
.kldoc dl.members dt { font-size: .9rem; margin-top: 8px; display: flex; flex-wrap: wrap; gap: 8px; align-items: baseline; scroll-margin-top: 64px; }
.kldoc dl.members dd { margin: 2px 0 6px 22px; }
.kldoc dl.members dd > :last-child { margin-bottom: 0; }
.kldoc a.anchor { color: var(--muted); text-decoration: none; font-family: var(--f-mono); font-size: .8rem; margin-right: 4px; }
.kldoc .note { font-size: .88rem; color: var(--muted); border-left: 3px solid var(--rule); padding: 4px 10px; }
.kldoc .legend { font-size: .88rem; }
.kldoc .tablewrap { overflow-x: auto; margin: 10px 0 14px; }
.kldoc table.regs { border-collapse: collapse; font-size: .85rem; min-width: 100%; display: table; margin: 0; }
.kldoc table.regs th, .kldoc table.regs td { border-bottom: 1px solid var(--rule); padding: 6px 12px 6px 0; text-align: left; vertical-align: top; }
.kldoc table.regs th { font-family: var(--f-display); font-weight: 600; white-space: nowrap; }
.kldoc table.regs td:first-child { white-space: nowrap; }
.kldoc table.regs tr { scroll-margin-top: 64px; }
.kldoc table.regs code { white-space: nowrap; }
.kldoc .fld { display: inline-block; white-space: nowrap; margin-right: 6px; }
.kldoc .regdoc { white-space: normal; font-size: .85rem; color: var(--muted); }
.kldoc .regdoc p { margin: 2px 0 0; }
.kldoc .item:target > .item-head, .kldoc dt:target, .kldoc tr:target { background: var(--accent-soft); border-radius: 4px; }
.kldoc .toc ul { columns: 2 260px; }
"#;
