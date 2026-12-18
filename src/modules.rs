//! Modules: one file is one module, named after the file.
//!
//! `use NAME;` finds NAME.kl in the importing file's directory, else klc's
//! built-in library lib/NAME.kl (a built-in library finds only built-in
//! ones); both is an error. Modules may use other modules, but not in a
//! cycle, and each is read once however many use it. `use NAME.{a, b};`
//! also brings those of NAME's `pub` items in unqualified.
//!
//! The program is still compiled as a whole: this pass loads every module
//! the program's file reaches and merges their items into one
//! `ast::Module`, each named by its key. The program's own items keep
//! their names (so a one-file program compiles exactly as before); a
//! module's are `module.name` (`display.text`), which is also how other
//! modules write them, and their name in the IR and the debug
//! information. Devices are global: a device (and its interrupt sources)
//! keeps its plain name wherever it is declared.
//!
//! The pass then resolves what it can without knowing local variables:
//! `use m.{a}` lists, and every qualified name, `m.x` in expressions,
//! `m.T` in types and struct literals, `m.E.V` in patterns, which it
//! rewrites to the name `m.x` (the key) after checking that `x` exists and
//! is `pub`. The checker resolves the unqualified names, which locals may
//! shadow: `Modules::key` gives the key a name written in some module
//! stands for.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::ast::{self, Block, Expr, ExprKind, ForIter, Item, PatKind, Pattern, RangeOp, Stmt, TypeExpr, TypeExprKind};
use crate::diag::{Diag, Diags, Source, Span};
use crate::{lexer, parser};

/// Where module texts come from.
pub struct Files<'a> {
    /// The text of klc's built-in library NAME (lib/NAME.kl), if any.
    pub library: &'a dyn Fn(&str) -> Option<String>,
    /// The text of a file: None if there is no such file, an error (why)
    /// if there is one that can't be read as text (the language server
    /// gives an open document's text rather than the file's).
    pub read: &'a dyn Fn(&Path) -> Option<Result<String, String>>,
    /// Modules to load besides those the file uses, for their devices
    /// (global) only: the language server checks a module that is open
    /// with the other modules of an open program that uses it.
    pub context: &'a [String],
}

/// One module: a file of the program.
#[derive(Clone, Debug, Default)]
pub struct ModInfo {
    /// The file's name without `.kl`.
    pub name: String,
    /// Its path in messages: as found next to the file that uses it, or
    /// `lib/NAME.kl` for a built-in library.
    pub path: String,
    /// The file on disk (None for a built-in library).
    pub disk: Option<PathBuf>,
    pub builtin: bool,
    /// The program's file is one of klc's libraries itself (`klc test
    /// lib/text.kl` in klc's checkout): it may call the runtime's
    /// functions as the library does (milestone N).
    pub own_library: bool,
    /// Its text's start in the position space all files share.
    pub base: u32,
    /// The modules it uses: name, module (None if not found) and the
    /// `use` declaration's span.
    pub uses: Vec<(String, Option<usize>, Span)>,
    /// What its `use m.{a}` declarations bring in: name -> (key, where the
    /// name is written).
    pub imports: HashMap<String, (String, Span)>,
    /// The `use` in the program's file through which this module was
    /// first reached (the language server reports a problem in a module
    /// that isn't open there).
    pub via: Option<Span>,
}

/// What an item is, for messages and the language server.
#[derive(Clone, Debug)]
pub struct ItemMeta {
    pub module: usize,
    /// Its name as declared (without the module).
    pub name: String,
    pub public: bool,
    /// Its name in the declaration.
    pub span: Span,
    /// "function", "struct", "enum", "constant" or "variable".
    pub kind: &'static str,
}

/// The program's modules: the program's file is module 0.
#[derive(Clone, Debug, Default)]
pub struct Modules {
    pub list: Vec<ModInfo>,
    /// Every item that parsed (not devices), by key.
    pub items: HashMap<String, ItemMeta>,
    /// Every item's key, those that failed to parse included.
    pub keys: HashSet<String>,
    /// Every device's name (they are global).
    pub devices: HashSet<String>,
    /// Milestone J's library regions loaded (plan §30.7): their positions
    /// (lib/slice.kl whole), for `Enums::j_ctx`.
    pub j_regions: Vec<(u32, u32)>,
}

impl Modules {
    /// The module whose text holds position `pos`.
    pub fn at(&self, pos: u32) -> usize {
        self.list.iter().rposition(|m| m.base <= pos).unwrap_or(0)
    }

    /// The key of the item that name `n`, written at `pos`, stands for
    /// (if it isn't a local variable): a qualified name (`display.text`,
    /// already checked) is one; else the module's own item, else one its
    /// `use m.{n}` brought in, else a device. The program's items aren't
    /// visible in its modules.
    pub fn key<'a>(&self, n: &'a str, pos: u32) -> Cow<'a, str> {
        if n.contains('.') {
            return Cow::Borrowed(n);
        }
        let m = self.at(pos);
        if m == 0 {
            // A program of one file takes its names as they are written, so
            // a name its failed `use m.{n}` brought in is reported where it
            // is used (U's); the prelude's modules don't make it two
            // (milestone W's review, R1).
            if self.keys.contains(n) || self.lone() {
                return Cow::Borrowed(n);
            }
            return match self.list[0].imports.get(n) {
                Some((k, _)) => Cow::Owned(k.clone()),
                None => Cow::Borrowed(n),
            };
        }
        let own = format!("{}.{n}", self.list[m].name);
        if self.keys.contains(&own) {
            return Cow::Owned(own);
        }
        if let Some((k, _)) = self.list[m].imports.get(n) {
            return Cow::Owned(k.clone());
        }
        if self.keys.contains(n) {
            // The program's file is klc's `cmp` itself (`klc test
            // lib/cmp.kl`, milestone W), which the prelude uses: its items
            // are the module's, `cmp.x` written there.
            if self.list[m].uses.iter().any(|(_, d, _)| *d == Some(0)) {
                return Cow::Borrowed(n);
            }
            // The program's item: not visible here.
            return Cow::Owned(own);
        }
        Cow::Borrowed(n)
    }

    /// Is the program's file its only module, the prelude's aside: no
    /// module of its own, and lib/cmp.kl only as the prelude uses it
    /// (milestone W's review, R1: U's "one module" stays one)?
    pub fn lone(&self) -> bool {
        self.list.iter().enumerate().skip(1).all(|(i, info)| {
            internal(&info.name) && !self.list.iter().any(|x| !internal(&x.name) && x.uses.iter().any(|(_, d, _)| *d == Some(i)))
        })
    }

    /// How the item `key` is written at position `pos`: its own name in its
    /// module or where `use m.{x}` brought it in, else its key.
    pub fn written(&self, key: &str, pos: u32) -> String {
        let m = self.at(pos);
        match self.items.get(key) {
            Some(it) if it.module == m || self.list.get(m).is_some_and(|x| x.imports.get(&it.name).is_some_and(|(k, _)| k == key)) => it.name.clone(),
            _ => key.to_string(),
        }
    }

    /// The key of item `x` of module `dep`: `dep.x`, by the module's own
    /// name (milestone W: `use cmp;` names the module `$cmp`), or `x` for
    /// the program's file (`klc test lib/cmp.kl`).
    pub fn item_key(&self, dep: usize, x: &str) -> String {
        if dep == 0 { x.to_string() } else { format!("{}.{x}", self.list[dep].name) }
    }

    /// Does code in module `m` see something of its own named `n`: an item
    /// of its module, a name its `use x.{n}` brings in, a device, or a
    /// module it uses? Then the prelude's `n` is hidden there (milestone W:
    /// the prelude's names come last, as in Rust).
    pub fn hides_prelude(&self, m: usize, n: &str) -> bool {
        let Some(info) = self.list.get(m) else { return false };
        let own = if m == 0 { n.to_string() } else { format!("{}.{n}", info.name) };
        self.keys.contains(&own) || info.imports.contains_key(n) || info.uses.iter().any(|(u, _, _)| u == n) || self.devices.contains(n)
    }

    /// The module used as `name` in module `m`, if it uses one so named
    /// (Some(None) if its `use` failed).
    pub fn used(&self, m: usize, name: &str) -> Option<(Option<usize>, Span)> {
        self.list.get(m)?.uses.iter().find(|(n, _, _)| n == name).map(|(_, id, sp)| (*id, *sp))
    }
}

/// Which file a module is, so each is read once.
#[derive(Clone, PartialEq, Eq, Hash)]
enum Identity {
    Disk(PathBuf),
    Lib(String),
}

struct Loader<'a> {
    files: &'a Files<'a>,
    src: &'a mut Source,
    diags: &'a mut Diags,
    parsed: Vec<ast::Module>,
    infos: Vec<ModInfo>,
    ids: HashMap<Identity, usize>,
    /// The modules being loaded, outermost first (for cycles).
    stack: Vec<usize>,
    /// Which of milestone J's and E's library names the program's files
    /// loaded so far name (identifier tokens, plan §30.7, §35.8; klc's own
    /// libraries aren't scanned, ED29).
    named: crate::jlib::Want,
    /// The library files with regions, loaded with some blanked: the
    /// module, its file (in `src`), its whole text and what was kept, for
    /// loading it again if a file loaded after it names more.
    j_blanked: Vec<(usize, usize, String, crate::jlib::Want)>,
}

fn identity(p: &Path) -> Identity {
    Identity::Disk(std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf()))
}

/// A file's module name: its name without `.kl`.
fn stem(path: &str) -> String {
    let p = Path::new(path);
    p.file_stem().map_or_else(|| path.to_string(), |s| s.to_string_lossy().into_owned())
}

/// Lex and parse the program's file and every module it reaches, then
/// resolve the modules' names (see the top of this file). The program's
/// file is `src`'s first file.
pub fn load(files: &Files, src: &mut Source, diags: &mut Diags) -> ast::Module {
    let Loaded { parsed, infos, regions } = load_files(files, src, diags);
    let mut m = merge(parsed, infos, diags);
    m.mods.j_regions = regions;
    m
}

/// `load` before `merge`: lex and parse the program's file and every
/// module it reaches (`klc dump-ast --modules` shows this).
pub fn load_files(files: &Files, src: &mut Source, diags: &mut Diags) -> Loaded {
    let root_path = src.files[0].path.clone();
    let tokens = lexer::lex(&src.files[0].text, 0, diags);
    let named = crate::jlib::tokens_names(&tokens);
    let root = parser::parse(tokens, diags);
    let own_library = (files.library)(&stem(&root_path)).is_some_and(|l| l == src.files[0].text);
    let info = ModInfo { name: stem(&root_path), path: root_path.clone(), disk: Some(PathBuf::from(&root_path)), builtin: false, own_library, base: 0, ..Default::default() };
    let mut l = Loader { files, src, diags, parsed: vec![root], infos: vec![info], ids: HashMap::new(), stack: Vec::new(), named, j_blanked: Vec::new() };
    l.ids.insert(identity(Path::new(&root_path)), 0);
    // `klc test lib/cmp.kl` in klc's checkout (milestone W): the file is
    // klc's `cmp` itself, which the prelude uses: one copy (and so for I's
    // `ops` and `num`).
    if own_library && let Some((n, _)) = internal_lib(&stem(&root_path)) {
        l.ids.insert(Identity::Lib(format!("${n}")), 0);
    }
    l.visit(0);
    // The context's modules: loaded, not used (their problems are the
    // program's).
    for name in files.context {
        if l.infos[0].uses.iter().any(|(n, _, _)| n == name) || l.infos[0].name == *name {
            continue;
        }
        let saved = std::mem::take(l.diags);
        let u = ast::Use { name: ast::Ident { name: name.clone(), span: Span::default() }, names: Vec::new(), listed: false, span: Span::default() };
        l.find(0, &u);
        *l.diags = saved;
    }
    // The prelude (milestone W): loaded with every program, after every
    // other module, under an identity no file can name.
    let u = ast::Use { name: ast::Ident { name: PRELUDE.into(), span: Span::default() }, names: Vec::new(), listed: false, span: Span::default() };
    l.find(0, &u);
    // Milestone I: lib/ops.kl and lib/num.kl too, whose traits and types the
    // operators and conversions reach by identity (`$ops`, `$num`); and
    // lib/iter.kl (I-b), which the prelude's `Iterator` uses (`$iter`,
    // loaded with the prelude).
    // (`KLC_NO_I_LIBS=1`, hidden, leaves them out: the board's measure of
    // what they cost, plan §28.8.)
    if std::env::var_os("KLC_NO_I_LIBS").is_none() {
        for lib in ["$ops", "$num"] {
            let u = ast::Use { name: ast::Ident { name: lib.into(), span: Span::default() }, names: Vec::new(), listed: false, span: Span::default() };
            l.find(0, &u);
        }
    }
    // Milestone J's library (plan §30.7) and E's (§35.8): each region set
    // whole when a file of the program names one of its names, else
    // blanked; lib/slice.kl left out without J's.
    let want = l.wanted();
    for (id, fi, text, used) in std::mem::take(&mut l.j_blanked) {
        if used == want {
            continue;
        }
        let base = l.infos[id].base as usize;
        l.src.files[fi].text = crate::jlib::blank(&text, want);
        let tokens = lexer::lex(&l.src.files[fi].text, base, l.diags);
        let mut parsed = parser::parse(tokens, l.diags);
        parsed.uses = std::mem::take(&mut l.parsed[id].uses);
        l.parsed[id] = parsed;
    }
    if want.j {
        if std::env::var_os("KLC_NO_I_LIBS").is_none() {
            let u = ast::Use { name: ast::Ident { name: SLICE.into(), span: Span::default() }, names: Vec::new(), listed: false, span: Span::default() };
            l.find(0, &u);
        }
    }
    let regions = crate::jlib::regions(&l.src.files, &l.infos);
    let Loader { parsed, infos, .. } = l;
    Loaded { parsed, infos, regions }
}

/// What `load_files` gives: each module's syntax tree as parsed (before
/// `merge`), its `ModInfo`, and the regions (`jlib::regions`).
pub struct Loaded {
    pub parsed: Vec<ast::Module>,
    pub infos: Vec<ModInfo>,
    pub regions: Vec<(u32, u32)>,
}

/// lib/slice.kl's internal identity (milestone J, plan §30.6.4): the
/// sorts' and `retain`'s helpers, which no file can name.
pub const SLICE: &str = "$slice";

/// The prelude's and lib/cmp.kl's module names (milestone W): internal, so
/// no file can name them and nothing of a program's clashes with them.
pub const PRELUDE: &str = "$prelude";
/// The libraries that yield to a program's own module of their name:
/// those added from milestone W on (WD24), and `atomic` (milestone Q2's,
/// Graham's reversal of its n6 in milestone X).
const YIELDING: &[&str] = &["cmp", "atomic", "ops", "num", "fixed", "iter", "hash", "collections", "process", "ascii", "fs", "child"];
pub const CMP: &str = "$cmp";

/// The libraries klc loads under an internal identity (`$cmp`, and
/// milestone I's `$ops` and `$num`), which `use cmp;` and the like name
/// unless the program has a module of that name: the name and the text.
pub fn internal_lib(name: &str) -> Option<(&'static str, String)> {
    match name {
        "cmp" => Some(("cmp", crate::driver::CMP_KL.to_string())),
        "ops" => Some(("ops", crate::driver::OPS_KL.to_string())),
        "num" => Some(("num", crate::driver::NUM_KL.to_string())),
        "iter" => Some(("iter", crate::driver::ITER_KL.to_string())),
        _ => None,
    }
}

/// Does a module of the program's own named `name` (`ops`, `num`) hide
/// klc's library of that name for module `m` (milestone I, plan §28.3.9):
/// one loaded, or a file `name.kl` beside `m`'s that `use name;` would
/// load?
pub fn local_shadow(mods: &Modules, m: usize, name: &str) -> bool {
    if !matches!(name, "ops" | "num" | "iter") {
        return false;
    }
    mods.list.iter().skip(1).any(|x| x.name == name && !x.builtin)
        || mods.list.get(m).and_then(|x| x.disk.as_ref()).and_then(|d| d.parent()).is_some_and(|dir| dir.join(format!("{name}.kl")).is_file())
}

/// Is `name` one of milestone I's libraries (`ops`, `num`, `fixed`, `iter`) in a
/// `KLC_NO_I_LIBS=1` build, which leaves them out (the board's measure of
/// their cost: main's front end)?
fn i_lib_off(name: &str) -> bool {
    matches!(name, "ops" | "num" | "fixed" | "iter") && std::env::var_os("KLC_NO_I_LIBS").is_some()
}

/// Is module `name` one of the prelude's (milestone W)?
pub fn internal(name: &str) -> bool {
    name.starts_with('$')
}

/// A key as users see it (milestone W): the prelude's items bare
/// (`$prelude.Ord` is `Ord`), lib/cmp.kl's as `cmp.x`.
pub fn shown_key(k: &str) -> std::borrow::Cow<'_, str> {
    if !k.contains('$') {
        return std::borrow::Cow::Borrowed(k);
    }
    std::borrow::Cow::Owned(k.replace("$prelude.", "").replace("$cmp.", "cmp.").replace("$ops.", "ops.").replace("$num.", "num.").replace("$iter.", "iter.").replace("$slice.", "slice."))
}

impl Loader<'_> {
    /// Which of milestone J's and E's region sets are wanted (plan §30.7,
    /// §35.8): not left out by `KLC_NO_J_LIBS=1`, and a file of the
    /// program loaded so far names one of its names (E's load J's too), or
    /// the language server or `klc doc` is loading?
    fn wanted(&self) -> crate::jlib::Want {
        crate::jlib::Want::of(self.named)
    }

    fn visit(&mut self, id: usize) {
        self.stack.push(id);
        let uses = std::mem::take(&mut self.parsed[id].uses);
        for u in &uses {
            let name = &u.name.name;
            if let Some(&(_, _, prev)) = self.infos[id].uses.iter().find(|(n, _, _)| n == name) {
                // `use m;` and `use m.{a};` may both be written; the same
                // `use` twice is a slip.
                let same = uses.iter().filter(|x| x.name.name == *name && !x.listed).count() > 1;
                if same && !u.listed {
                    self.diags.push(Diag::error(u.name.span, format!("`use {name};` appears twice")).note(Some(prev), "the first is here"));
                }
                continue;
            }
            let dep = self.find(id, u);
            if let Some(dep) = dep
                && let Some(k) = self.stack.iter().position(|&x| x == dep)
            {
                let mut cycle: Vec<&str> = self.stack[k..].iter().map(|&x| self.infos[x].name.as_str()).collect();
                cycle.push(&self.infos[dep].name);
                let chain = cycle.join(" -> ");
                let d = if dep == id {
                    Diag::error(u.name.span, format!("module `{name}` can't use itself")).note(None, "a module's own items are visible in it without `use`")
                } else {
                    Diag::error(u.name.span, format!("`use {name};` makes a cycle of modules: {chain}"))
                        .note(None, "a module is compiled after the modules it uses, so modules can't use each other in a cycle")
                        .help("move what the modules in the cycle share into a module of its own, which they can all use")
                };
                self.diags.push(d);
                self.infos[id].uses.push((name.clone(), None, u.span));
                continue;
            }
            self.infos[id].uses.push((name.clone(), dep, u.span));
        }
        // `use` lists, kept for `merge`.
        self.parsed[id].uses = uses;
        self.stack.pop();
    }

    /// The module `use u` names, loading it (and what it uses) if it is
    /// new; None if there is none (reported).
    fn find(&mut self, from: usize, u: &ast::Use) -> Option<usize> {
        let name = &u.name.name;
        // (`KLC_NO_I_LIBS=1`: milestone I's libraries aren't there, as on
        // main: the verification's NIT 10.)
        let lib = (self.files.library)(name).filter(|_| !i_lib_off(name));
        // The prelude (milestone W), and lib/cmp.kl, which it uses: by
        // their internal identities. A file's own `cmp.kl` comes first, with
        // no ambiguity (libraries added from W on yield to a program's own
        // module, plan §25.3).
        let internal = if name == PRELUDE {
            // (`KLC_NO_I_LIBS=1`: without milestone I's conversion traits
            // too, the prelude's last items, so that "without" is main's
            // front end: the tools review's T15.)
            let mut text = crate::driver::PRELUDE_KL;
            if std::env::var_os("KLC_NO_I_LIBS").is_some()
                && let Some(i) = text.find("/// A conversion that can't fail (milestone I)")
            {
                text = &text[..i];
            }
            Some((PRELUDE.to_string(), text.to_string()))
        } else if name == SLICE {
            Some((SLICE.to_string(), crate::driver::SLICE_KL.to_string()))
        } else if let Some(n) = name.strip_prefix('$').filter(|n| internal_lib(n).is_some()) {
            // Loaded with every program (milestone I's `$ops`, `$num`).
            let (n, text) = internal_lib(n).unwrap();
            Some((format!("${n}"), text))
        } else if let Some((n, text)) = internal_lib(name).filter(|_| !i_lib_off(name)) {
            let dir = self.infos[from].disk.as_ref().and_then(|p| p.parent()).map(Path::to_path_buf).unwrap_or_default();
            let local = dir.join(format!("{n}.kl"));
            match (self.infos[from].builtin, (self.files.read)(&local)) {
                // (klc's own lib/cmp.kl, in klc's checkout, is klc's.)
                (false, Some(Ok(t))) if t == text => Some((format!("${n}"), text)),
                (false, Some(_)) => None,
                _ => Some((format!("${n}"), text)),
            }
        } else {
            None
        };
        if let Some((iname, text)) = internal {
            let ident = Identity::Lib(iname.clone());
            if let Some(&id) = self.ids.get(&ident) {
                return Some(id);
            }
            let path = format!("lib/{}.kl", &iname[1..]);
            // Milestone J's and E's regions (plan §30.7, §35.8), blanked
            // unless a file of the program loaded so far names their names
            // (`load` loads them again if one loaded later does).
            let j_lib = iname == PRELUDE || iname == "$iter" || iname == SLICE;
            let want = self.wanted();
            let blanked = j_lib && want != crate::jlib::Want::ALL;
            let whole = blanked.then(|| (text.clone(), want));
            let text = if blanked { crate::jlib::blank(&text, want) } else { text };
            let base = self.src.add(path.clone(), text);
            let tokens = lexer::lex(&self.src.files.last().unwrap().text, base, self.diags);
            let parsed = parser::parse(tokens, self.diags);
            let id = self.infos.len();
            if let Some((whole, want)) = whole {
                self.j_blanked.push((id, self.src.files.len() - 1, whole, want));
            }
            let via = if from == 0 { Some(u.span).filter(|sp| *sp != Span::default()) } else { self.infos[from].via };
            self.infos.push(ModInfo { name: iname, path, disk: None, builtin: true, base: base as u32, via, ..Default::default() });
            self.parsed.push(parsed);
            self.ids.insert(ident, id);
            self.visit(id);
            return Some(id);
        }
        let (ident, path, text, builtin) = if self.infos[from].builtin {
            match lib {
                Some(t) => (Identity::Lib(name.clone()), format!("lib/{name}.kl"), t, true),
                None => {
                    self.diags.push(Diag::error(u.name.span, format!("klc has no built-in library `{name}`")).note(None, "a built-in library can use only other built-in libraries"));
                    return None;
                }
            }
        } else {
            let dir = self.infos[from].disk.as_ref().and_then(|p| p.parent()).map(Path::to_path_buf).unwrap_or_default();
            let local = dir.join(format!("{name}.kl"));
            let local_text = match (self.files.read)(&local) {
                Some(Ok(t)) => Some(t),
                // A file that is there but can't be read is an error, not
                // a reason to take a built-in library of the same name.
                Some(Err(why)) => {
                    self.diags.push(Diag::error(u.name.span, format!("can't read `{}`: {why}", local.display())).note(None, format!("`use {name};` names module `{name}`, the file `{}`", local.display())));
                    return None;
                }
                None => None,
            };
            // klc's own library file tested in klc's checkout (`klc test
            // lib/random.kl`, milestone P's review): it and the file next to
            // it are klc's libraries themselves, so that file is the
            // built-in library, not a second module of its name.
            let own_library = |me: &ModInfo, t: &str, l: &str| {
                t == l
                    && me.disk.as_ref().is_some_and(|d| {
                        matches!((self.files.read)(d), Some(Ok(mine)) if (self.files.library)(&me.name).is_some_and(|b| b == mine))
                    })
            };
            match (local_text, lib) {
                (Some(t), Some(l)) if own_library(&self.infos[from], &t, &l) => (Identity::Lib(name.clone()), format!("lib/{name}.kl"), l, true),
                // A library added from milestone W on yields to the
                // program's own module of its name (plan §25.3, WD24).
                (Some(t), Some(_)) if YIELDING.contains(&name.as_str()) => (identity(&local), local.display().to_string(), t, false),
                (Some(t), Some(_)) => {
                    self.diags.push(
                        Diag::error(u.name.span, format!("`use {name};` is ambiguous: there is a file `{}`, and klc has a built-in library `{name}`", local.display()))
                            .note(None, format!("`{}` and klc's `lib/{name}.kl` would both be module `{name}`", local.display()))
                            .help(format!("rename `{}` (a module is named after its file)", local.display())),
                    );
                    (identity(&local), local.display().to_string(), t, false)
                }
                (Some(t), None) => (identity(&local), local.display().to_string(), t, false),
                (None, Some(t)) => (Identity::Lib(name.clone()), format!("lib/{name}.kl"), t, true),
                (None, None) => {
                    self.diags.push(
                        Diag::error(u.name.span, format!("no module `{name}`: there is no file `{}`, and klc has no built-in library `{name}`", local.display()))
                            .note(None, format!("klc's built-in libraries are: {}", crate::driver::LIBRARY_NAMES.iter().filter(|n| !i_lib_off(n)).map(|n| format!("`{n}`")).collect::<Vec<_>>().join(", "))),
                    );
                    return None;
                }
            }
        };
        if let Some(&id) = self.ids.get(&ident) {
            // One file under two names (a link): it would be two modules.
            if self.infos[id].name != *name {
                let other = &self.infos[id];
                self.diags.push(
                    Diag::error(u.name.span, format!("`{path}` and `{}` are the same file, so `{name}` would be module `{}` again under another name", other.path, other.name))
                        .note(None, "a file is one module, with one name: its file's (one of the two names is a link to the other)")
                        .help(format!("write `use {};`", other.name)),
                );
                return None;
            }
            return Some(id);
        }
        let base = self.src.add(path.clone(), text);
        let tokens = lexer::lex(&self.src.files.last().unwrap().text, base, self.diags);
        // (The program's own files only: klc's libraries can't call the
        // regions' code outside them, ED29.)
        if !builtin {
            let w = crate::jlib::tokens_names(&tokens);
            self.named.j |= w.j;
            self.named.e |= w.e;
            self.named.v |= w.v;
        }
        let parsed = parser::parse(tokens, self.diags);
        let id = self.infos.len();
        let via = if from == 0 { Some(u.span).filter(|sp| *sp != Span::default()) } else { self.infos[from].via };
        let disk = if builtin { None } else { Some(PathBuf::from(&path)) };
        self.infos.push(ModInfo { name: name.clone(), path, disk, builtin, base: base as u32, via, ..Default::default() });
        self.parsed.push(parsed);
        self.ids.insert(ident, id);
        self.visit(id);
        Some(id)
    }
}

/// An item's declared name, its kind and `pub` (None for devices and
/// handlers, which have no key).
fn item_name(item: &mut Item) -> Option<(&mut ast::Ident, &'static str, bool)> {
    match item {
        Item::Fn(f) => Some((&mut f.name, "function", f.public)),
        Item::Struct(s) => Some((&mut s.name, "struct", s.public)),
        Item::Enum(e) => Some((&mut e.name, "enum", e.public)),
        Item::Global(g) => {
            let kind = if g.mutable { "variable" } else { "constant" };
            Some((&mut g.name, kind, g.public))
        }
        Item::Trait(t) => Some((&mut t.name, "trait", t.public)),
        Item::Device(_) | Item::Interrupt(_) | Item::Every(_) | Item::Impl(_) => None,
    }
}

/// Merge the modules' items into one tree, named by their keys, and
/// resolve what is resolved here.
fn merge(parsed: Vec<ast::Module>, mut infos: Vec<ModInfo>, diags: &mut Diags) -> ast::Module {
    let mut mods = Modules::default();
    let mut out = ast::Module::default();
    let mut uses_of: Vec<Vec<ast::Use>> = Vec::new();
    for (m, pm) in parsed.into_iter().enumerate() {
        let mname = infos[m].name.clone();
        let qualify = |n: &str| if m == 0 { n.to_string() } else { format!("{mname}.{n}") };
        for mut item in pm.items {
            match &item {
                Item::Device(d) => {
                    mods.devices.insert(d.name.name.clone());
                }
                Item::Interrupt(d) if m != 0 => {
                    diags.push(
                        Diag::error(d.span, format!("an `interrupt` handler must be in the program's file, not in module `{mname}`"))
                            .note(None, "a source has one handler for the whole program, so handlers belong to the program")
                            .help("write the handler in the program's file, and call the module's functions from it"),
                    );
                    continue;
                }
                Item::Every(e) if m != 0 => {
                    diags.push(
                        Diag::error(e.span, format!("an `every` handler must be in the program's file, not in module `{mname}`"))
                            .note(None, "the `every` handlers share the program's one timer, so they belong to the program")
                            .help("write the `every` in the program's file, and call the module's functions from it"),
                    );
                    continue;
                }
                Item::Fn(f) if f.method.is_some() => {
                    // A method or associated function (milestone R): keyed
                    // `Type::name` after its type's key, `m.Type::name` in
                    // module `m`. Not a module item: it is reached through
                    // its type.
                    let Item::Fn(f) = &mut item else { unreachable!() };
                    let md = f.method.as_ref().unwrap();
                    // A trait's `impl`'s (milestone W): an opaque key,
                    // `impl#N::m`, never split (plan §25.11).
                    f.name.name = match &md.trait_ {
                        Some(ast::TraitPart::Impl { id }) => format!("impl#{id}::{}", f.name.name),
                        _ => format!("{}::{}", qualify(&md.ty.name), f.name.name),
                    };
                    out.items.push(item);
                    continue;
                }
                // An inherent constant (milestone I): keyed `Type::NAME`
                // after its type's key, reached through its type.
                Item::Global(gl) if gl.owner.is_some() => {
                    let Item::Global(gl) = &mut item else { unreachable!() };
                    let owner = gl.owner.as_ref().unwrap().name.clone();
                    gl.name.name = format!("{}::{}", qualify(&owner), gl.name.name);
                    out.items.push(item);
                    continue;
                }
                Item::Fn(f) if m != 0 && f.name.name == "main" => {
                    diags.push(
                        Diag::error(f.name.span, format!("`fn main` must be in the program's file, not in module `{mname}`"))
                            .note(None, format!("the program starts at the `main` of the file given to klc; `{}` is a module it uses", infos[m].path))
                            .help("rename this function, or build this file as a program of its own"),
                    );
                }
                _ => {}
            }
            if let Some((name, kind, public)) = item_name(&mut item) {
                let key = qualify(&name.name);
                mods.keys.insert(key.clone());
                mods.items.entry(key.clone()).or_insert(ItemMeta { module: m, name: name.name.clone(), public, span: name.span, kind });
                name.name = key;
            }
            out.items.push(item);
        }
        for b in pm.broken {
            let key = qualify(&b);
            mods.keys.insert(key.clone());
            out.broken.push(key);
        }
        out.impls.extend(pm.impls);
        out.move_names.extend(pm.move_names);
        out.lt_cuts.extend(pm.lt_cuts);
        uses_of.push(pm.uses);
    }
    // `use m.{a, b}`, and module names that clash.
    mods.list = std::mem::take(&mut infos);
    for (m, uses) in uses_of.iter().enumerate() {
        for u in uses {
            let Some((dep, _)) = mods.used(m, &u.name.name) else { continue };
            for a in &u.names {
                let key = match dep {
                    Some(dep) => mods.item_key(dep, &a.name),
                    None => format!("{}.{}", u.name.name, a.name),
                };
                let found = match dep {
                    Some(dep) => check_ref(&mods, dep, &u.name.name, &a.name, a.span, &mut out.broken, diags),
                    None => {
                        out.broken.push(key.clone());
                        false
                    }
                };
                if !found {
                    // Recorded, so its uses aren't reported again.
                    mods.list[m].imports.entry(a.name.clone()).or_insert((key, a.span));
                    continue;
                }
                let module_extern = |k: &str| out.items.iter().any(|it| matches!(it, Item::Fn(f) if f.name.name == k && matches!(f.abi, ast::FnAbi::Extern(_))));
                if crate::names::BUILTIN_FUNCS.contains(&a.name.as_str()) && module_extern(&key) {
                    // A module's C function may have a built-in's name
                    // (`c.free`), but only qualified: here `free` is Kl's.
                    // (Any other item of that name is an error already.)
                    diags.push(
                        Diag::error(a.span, format!("`{}` is a built-in function, so `{key}` can't be brought in unqualified", a.name))
                            .help(format!("write `{key}` where you call it, and leave `{}` out of the list", a.name)),
                    );
                    continue;
                }
                if let Some((prev, at)) = mods.list[m].imports.get(&a.name) {
                    let what = if *prev == key { format!("`{}` is brought in twice", a.name) } else { format!("`{}` is brought in from two modules (`{prev}` and `{key}`)", a.name) };
                    diags.push(Diag::error(a.span, what).note(Some(*at), "it is brought in here first"));
                    continue;
                }
                let own = if m == 0 { a.name.clone() } else { format!("{}.{}", mods.list[m].name, a.name) };
                if let Some(it) = mods.items.get(&own) {
                    diags.push(
                        Diag::error(a.span, format!("`use {}.{{{}}}` brings in `{}`, but this module defines a {} `{}` too", u.name.name, a.name, a.name, it.kind, a.name))
                            .note(Some(it.span), format!("the {} `{}` is defined here", it.kind, a.name))
                            .help(format!("rename one, or leave `{}` out of the list and write `{key}`", a.name)),
                    );
                    continue;
                }
                if mods.devices.contains(&a.name) {
                    diags.push(
                        Diag::error(a.span, format!("`{}` is already the name of a device", a.name))
                            .note(None, "devices are visible in every module, so nothing brought in may take a device's name")
                            .help(format!("leave `{}` out of the list and write `{key}`", a.name)),
                    );
                    continue;
                }
                mods.list[m].imports.insert(a.name.clone(), (key, a.span));
            }
        }
    }
    // Module names that clash, once the names brought in are known.
    for (m, uses) in uses_of.iter().enumerate() {
        // (Not the prelude's own `use cmp;`, milestone W.)
        if !internal(&mods.list[m].name) {
            module_clashes(&mods, m, uses, diags);
        }
    }
    // Qualified names.
    let mut broken = std::mem::take(&mut out.broken);
    for item in &mut out.items {
        let m = mods.at(item_span(item).lo);
        let mut r = Rewriter { mods: &mods, m, diags, broken: &mut broken, tparams: Vec::new() };
        r.item(item);
    }
    out.broken = broken;
    out.uses = uses_of.into_iter().next().unwrap_or_default();
    out.mods = mods;
    out
}

/// A module name that is also the name of something else module `m` sees.
fn module_clashes(mods: &Modules, m: usize, uses: &[ast::Use], diags: &mut Diags) {
    let mut seen: Vec<&str> = Vec::new();
    for u in uses {
        let n = &u.name.name;
        if seen.contains(&n.as_str()) {
            continue;
        }
        // `Option`, `Result` and their variants (milestone O) name built-in
        // things: `Ok.x` or `Option.x` couldn't also be a module's item.
        if let Some(what) = reserved_module(n) {
            seen.push(n);
            diags.push(
                Diag::error(u.name.span, format!("a module can't be named `{n}`: {what}"))
                    .help(format!("rename the file `{n}.kl`")),
            );
            continue;
        }
        if !matches!(mods.used(m, n), Some((Some(_), _))) {
            continue;
        }
        seen.push(n);
        let own = if m == 0 { n.clone() } else { format!("{}.{n}", mods.list[m].name) };
        if let Some(it) = mods.items.get(&own) {
            diags.push(
                Diag::error(u.name.span, format!("module `{n}` has the same name as a {} of this module", it.kind))
                    .note(Some(it.span), format!("the {} `{n}` is defined here", it.kind))
                    .note(None, format!("`{n}.x` must mean one thing: an item of module `{n}`"))
                    .help(format!("rename the {}", it.kind)),
            );
        } else if let Some((key, at)) = mods.list[m].imports.get(n) {
            let from = key.split_once('.').map_or("", |(x, _)| x);
            diags.push(
                Diag::error(u.name.span, format!("module `{n}` has the same name as `{key}`, which `use {from}.{{{n}}}` brings in as `{n}`"))
                    .note(Some(*at), format!("`{key}` is brought in as `{n}` here"))
                    .note(None, format!("`{n}.x` must mean one thing: an item of module `{n}`"))
                    .help(format!("leave `{n}` out of the list and write `{key}`")),
            );
        } else if mods.devices.contains(n) {
            diags.push(
                Diag::error(u.name.span, format!("module `{n}` has the same name as a device"))
                    .note(None, format!("devices are visible in every module, so `{n}.x` would mean both a register and a module's item")),
            );
        }
    }
}

/// Why `n` can't name a module, if it can't: a built-in type, or a variant
/// written bare (milestone O).
fn reserved_module(n: &str) -> Option<&'static str> {
    match n {
        "Option" | "Result" => Some("it is a built-in type"),
        "Some" | "None" => Some("it is a variant of the built-in `Option`"),
        "Ok" | "Err" => Some("it is a variant of the built-in `Result`"),
        // Milestone U (D24): W's prelude traits.
        _ if crate::types::Bound::from_name(n).is_some() => Some("it is the name of a bound (a trait from milestone W on)"),
        _ => None,
    }
}

/// Check a use of `x` from module `dep` (written `mname.x` at `span`):
/// it must exist and be `pub`. Reports a problem (and marks the key as
/// broken, so the checker doesn't report it again).
/// The built-ins klc's library `os` has besides its items: `os.eprint`,
/// which takes any number of values as `print` does, so it can't be a Kl
/// function (milestone S).
pub const OS_BUILTINS: &[&str] = &["eprint"];

fn check_ref(mods: &Modules, dep: usize, mname: &str, x: &str, span: Span, broken: &mut Vec<String>, diags: &mut Diags) -> bool {
    let key = mods.item_key(dep, x);
    // A built-in of klc's library `os`, called like `print` (milestone S).
    if mods.list[dep].builtin && mods.list[dep].name == "os" && OS_BUILTINS.contains(&x) {
        return true;
    }
    match mods.items.get(&key) {
        Some(it) if it.public => true,
        Some(it) => {
            let path = &mods.list[dep].path;
            let what = match it.kind {
                "function" => "fn",
                "struct" => "struct",
                "enum" => "enum",
                "constant" => "let",
                _ => "var",
            };
            diags.push(
                Diag::error(span, format!("the {} `{x}` is private to module `{mname}`", it.kind))
                    .note(Some(it.span), format!("`{x}` is declared here, without `pub`"))
                    .help(format!("if other modules should use it, add `pub` in {path}: `pub {what} {x}`")),
            );
            true
        }
        None if mods.keys.contains(&key) => true,
        None => {
            let mut d = Diag::error(span, format!("module `{mname}` has no item `{x}`"));
            // The program's own module hiding klc's library of its name
            // (milestone I, plan §28.3.9, XD6's way; the tools review's
            // T13): `ops.Sub` meant klc's.
            let hidden = (!mods.list[dep].builtin)
                .then(|| internal_lib(&mods.list[dep].name))
                .flatten()
                .is_some_and(|(_, text)| ["trait", "struct", "enum", "fn"].iter().any(|k| text.contains(&format!("pub {k} {x}"))));
            if hidden {
                d = d
                    .note(None, format!("`{x}` is an item of klc's library `{mname}`, but this program's own module `{mname}` hides that library, so klc's `{mname}.{x}` can't be named here"))
                    .help(format!("rename the program's `{mname}.kl` (and its `use {mname};`) to name klc's `{mname}.{x}`"));
                diags.push(d);
                broken.push(key);
                return false;
            }
            if mods.devices.contains(x) {
                d = d.note(None, format!("`{x}` is a device, and devices are visible in every module: write `{x}`, not `{mname}.{x}`"));
            } else {
                let pubs: Vec<&str> = {
                    let mut v: Vec<&str> = mods.items.iter().filter(|(_, it)| it.module == dep && it.public).map(|(_, it)| it.name.as_str()).collect();
                    v.sort();
                    v
                };
                if pubs.is_empty() {
                    d = d.note(None, format!("module `{mname}` ({}) has no `pub` items", mods.list[dep].path));
                } else if pubs.len() <= 12 {
                    d = d.note(None, format!("its `pub` items are: {}", pubs.iter().map(|n| format!("`{n}`")).collect::<Vec<_>>().join(", ")));
                }
                // The span is the name alone, or `m.x` (milestone L).
                if let Some(sugg) = crate::diag::suggest(x, pubs.iter().copied()) {
                    let text = if (span.hi - span.lo) as usize == x.len() { sugg.clone() } else { format!("{mname}.{sugg}") };
                    d = d.help(format!("did you mean `{mname}.{sugg}`?")).fix(format!("change `{x}` to `{sugg}`"), vec![(span, text)]);
                }
            }
            diags.push(d);
            broken.push(key);
            false
        }
    }
}

fn item_span(item: &Item) -> Span {
    match item {
        Item::Fn(f) => f.name.span,
        Item::Struct(s) => s.name.span,
        Item::Enum(e) => e.name.span,
        Item::Device(d) => d.name.span,
        Item::Global(g) => g.name.span,
        Item::Interrupt(d) => d.span,
        Item::Every(e) => e.span,
        Item::Trait(t) => t.name.span,
        Item::Impl(i) => i.span,
    }
}

/// Rewrites the qualified names in one module's item.
struct Rewriter<'a> {
    mods: &'a Modules,
    m: usize,
    diags: &'a mut Diags,
    broken: &'a mut Vec<String>,
    /// The type parameters of the item being rewritten (milestone I: `T` of
    /// `T.Item` names one, not a module).
    tparams: Vec<String>,
}

impl Rewriter<'_> {
    /// Can `head`, the first name of a dotted type, start a projection
    /// (milestone I): `Self`, a type parameter of the item, or one of the
    /// program's types?
    fn projection_head(&self, head: &str) -> bool {
        if self.mods.used(self.m, head).is_some() {
            return false;
        }
        head == "Self" || self.tparams.iter().any(|p| p == head) || {
            let k = self.mods.key(head, self.mods.list.get(self.m).map_or(0, |x| x.base));
            self.mods.keys.contains(k.as_ref())
        }
    }

    fn item(&mut self, item: &mut Item) {
        self.tparams = match &*item {
            Item::Fn(f) => f.generics.iter().chain(f.method.iter().flat_map(|m| m.generics.iter())).map(|g| g.name.name.clone()).collect(),
            Item::Impl(i) => i.generics.iter().map(|g| g.name.name.clone()).collect(),
            Item::Trait(t) => t.params.iter().map(|p| p.name.name.clone()).collect(),
            _ => Vec::new(),
        };
        match item {
            Item::Fn(f) => {
                // Bounds name traits (milestone W): `m.Shape`.
                let mut gps: Vec<&mut ast::GenericParam> = f.generics.iter_mut().collect();
                let mut wps: Vec<&mut ast::WherePred> = f.wheres.iter_mut().collect();
                if let Some(md) = &mut f.method {
                    gps.extend(md.generics.iter_mut());
                    wps.extend(md.wheres.iter_mut());
                }
                for gp in gps {
                    for b in &mut gp.bounds {
                        self.bound(b);
                    }
                }
                for w in wps {
                    self.where_pred(w);
                }
                for p in &mut f.params {
                    self.ty(&mut p.ty);
                }
                if let Some(t) = &mut f.ret {
                    self.ty(t);
                }
                self.block(&mut f.body);
            }
            Item::Struct(s) => s.fields.iter_mut().for_each(|f| self.ty(&mut f.ty)),
            Item::Enum(e) => {
                if let Some(t) = &mut e.tag {
                    self.ty(t);
                }
                for v in &mut e.variants {
                    v.fields.iter_mut().flatten().for_each(|t| self.ty(t));
                }
            }
            Item::Device(d) => {
                for r in &mut d.regs {
                    r.modes.iter_mut().filter_map(|(_, t, _)| t.as_mut()).for_each(|t| self.ty(t));
                    r.fields.iter_mut().filter_map(|f| f.ty.as_mut()).for_each(|t| self.ty(t));
                }
            }
            Item::Global(g) => {
                if let Some(t) = &mut g.ty {
                    self.ty(t);
                }
                self.expr(&mut g.init);
            }
            Item::Interrupt(d) => self.block(&mut d.body),
            Item::Every(e) => self.block(&mut e.body),
            Item::Trait(t) => {
                for b in &mut t.supers {
                    self.bound(b);
                }
                // Milestone I: defaults, associated types' bounds, constants.
                for p in &mut t.params {
                    if let Some(d) = &mut p.default {
                        self.ty(d);
                    }
                }
                for a in &mut t.assoc {
                    a.bounds.iter_mut().for_each(|b| self.bound(b));
                }
                for c in &mut t.consts {
                    self.ty(&mut c.ty);
                    if let Some(v) = &mut c.value {
                        self.expr(v);
                    }
                }
            }
            Item::Impl(i) => {
                self.bound(&mut i.trait_);
                for gp in &mut i.generics {
                    for b in &mut gp.bounds {
                        self.bound(b);
                    }
                }
                self.ty(&mut i.head);
                for w in &mut i.wheres {
                    self.where_pred(w);
                }
                for (_, t) in &mut i.assoc {
                    self.ty(t);
                }
                for c in &mut i.consts {
                    self.ty(&mut c.ty);
                    if let Some(v) = &mut c.value {
                        self.expr(v);
                    }
                }
            }
        }
    }

    /// A bound (milestone I): its trait's name, its arguments, its
    /// bindings' types.
    fn bound(&mut self, b: &mut ast::BoundRef) {
        let sp = b.name.span;
        self.path(&mut b.name.name, sp, "trait");
        b.args.iter_mut().for_each(|t| self.ty(t));
        b.bindings.iter_mut().for_each(|(_, t)| self.ty(t));
    }

    /// A `where` predicate (milestone I).
    fn where_pred(&mut self, w: &mut ast::WherePred) {
        self.ty(&mut w.ty);
        w.bounds.iter_mut().for_each(|b| self.bound(b));
    }

    /// A qualified name `m.x` written at `span` (in a type, a struct
    /// literal or a pattern, where it can be nothing else): checked; it
    /// stays as it is, the key.
    fn path(&mut self, name: &mut String, span: Span, what: &str) {
        let Some((m, x)) = name.split_once('.') else { return };
        match self.mods.used(self.m, m) {
            Some((Some(dep), _)) => {
                check_ref(self.mods, dep, m, x, span, self.broken, self.diags);
                // The key, by the module's own name (milestone W's `cmp`).
                let key = self.mods.item_key(dep, x);
                *name = key;
            }
            Some((None, _)) => self.broken.push(name.to_string()),
            None if local_shadow(self.mods, self.m, m) => {
                // `use ops;` would bring in the program's own `ops.kl`, not
                // klc's library (milestone I, plan §28.3.9; the
                // verification's MINOR 8).
                if !self.broken.iter().any(|b| b == name) {
                    self.diags.push(
                        Diag::error(span, format!("unknown {what} `{name}`: this file doesn't use a module `{m}`"))
                            .note(None, format!("this program's own `{m}.kl` would be the module `use {m};` brings in, and it hides klc's library `{m}`"))
                            .help(format!("rename the program's `{m}.kl` to name klc's `{name}`")),
                    );
                    self.broken.push(name.to_string());
                }
            }
            None => {
                if !self.broken.iter().any(|b| b == name) {
                    self.diags.push(
                        Diag::error(span, format!("unknown {what} `{name}`: this file doesn't use a module `{m}`"))
                            .help(format!("to use module `{m}`'s items, add `use {m};` to this file")),
                    );
                    self.broken.push(name.to_string());
                }
            }
        }
    }

    fn ty(&mut self, t: &mut TypeExpr) {
        match &mut t.kind {
            // `m.Type`, and from milestone I `m.Type.Item`: the module's
            // item's key and the names after it; `T.Item`, `Self.Item` and
            // `Fib.Item` (a type parameter or a type first): names.rs
            // resolves the projection.
            TypeExprKind::Name(n) if n.contains('.') && (n.matches('.').count() >= 2 || self.projection_head(n.split('.').next().unwrap_or(""))) => {
                let (head, rest) = n.split_once('.').unwrap();
                if self.mods.used(self.m, head).is_some() {
                    let (x, more) = rest.split_once('.').unwrap();
                    let mut key = format!("{head}.{x}");
                    let at = Span { lo: t.span.lo, hi: t.span.lo + key.len() as u32 };
                    self.path(&mut key, at, "type");
                    *n = format!("{key}.{more}");
                } else if !self.projection_head(head) {
                    let mut whole = n.clone();
                    self.path(&mut whole, t.span, "type");
                }
            }
            TypeExprKind::Name(n) => {
                self.path(n, t.span, "type");
            }
            TypeExprKind::Qualified(x, b, _) => {
                self.ty(x);
                self.bound(b);
            }
            // `dyn m.Shape` (milestone Y): the trait's name, as a bound's.
            TypeExprKind::Object(b) => self.bound(b),
            TypeExprKind::Array(n, e) => {
                self.expr(n);
                self.ty(e);
            }
            TypeExprKind::Slice(e, _) | TypeExprKind::Ptr(e, _) | TypeExprKind::Box(e) | TypeExprKind::Dyn(e) => self.ty(e),
            TypeExprKind::Fn(ps, r) => {
                ps.iter_mut().for_each(|p| self.ty(p));
                if let Some(r) = r {
                    self.ty(r);
                }
            }
            // `m.Stack<i64>` (milestone U): the name is checked as a type's.
            TypeExprKind::Generic(n, args) => {
                let span = n.span;
                self.path(&mut n.name, span, "type");
                args.iter_mut().for_each(|a| self.ty(a));
            }
            TypeExprKind::Tuple(args) => args.iter_mut().for_each(|a| self.ty(a)),
            TypeExprKind::Unit | TypeExprKind::Never => {}
        }
    }

    /// The enums and structs a pattern names (`m.E.V`, `m.P { .. }`), at
    /// any depth (milestone Q).
    fn pat(&mut self, p: &mut Pattern) {
        match &mut p.kind {
            PatKind::Variant { enum_name, fields, .. } => {
                let sp = enum_name.span;
                self.path(&mut enum_name.name, sp, "enum");
                fields.iter_mut().flatten().for_each(|q| self.pat(q));
            }
            PatKind::Builtin { fields, .. } => fields.iter_mut().flatten().for_each(|q| self.pat(q)),
            PatKind::Tuple(ps) | PatKind::Or(ps) => ps.iter_mut().for_each(|q| self.pat(q)),
            PatKind::Struct { name, fields, .. } => {
                let sp = name.span;
                self.path(&mut name.name, sp, "struct");
                fields.iter_mut().for_each(|(_, q)| self.pat(q));
            }
            PatKind::Range { lo, hi, .. } => lo.iter_mut().chain(hi.iter_mut()).for_each(|q| self.pat(q)),
            PatKind::At(_, q) => self.pat(q),
            PatKind::Wild | PatKind::Bind(_) | PatKind::Int(_) | PatKind::Bool(_) | PatKind::Unit | PatKind::Str(_) | PatKind::Rest => {}
        }
    }

    fn block(&mut self, b: &mut Block) {
        for s in &mut b.stmts {
            self.stmt(s);
        }
        if let Some(t) = &mut b.tail {
            self.expr(t);
        }
    }

    fn stmt(&mut self, s: &mut Stmt) {
        match s {
            Stmt::Let { ty, init, .. } => {
                if let Some(t) = ty {
                    self.ty(t);
                }
                self.expr(init);
            }
            Stmt::Assign { place, value, .. } => {
                self.expr(place);
                self.expr(value);
            }
            Stmt::Defer(s) => self.stmt(s),
            Stmt::WaitUntil(e, _) => self.expr(e),
            Stmt::Expr { expr, .. } => self.expr(expr),
            Stmt::LetElse { pat, ty, init, els, .. } => {
                self.pat(pat);
                if let Some(t) = ty {
                    self.ty(t);
                }
                self.expr(init);
                if let Some(els) = els {
                    self.block(els);
                }
            }
        }
    }

    fn expr(&mut self, e: &mut Expr) {
        match &mut e.kind {
            ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Char(_) | ExprKind::Bool(_) | ExprKind::Str(_) | ExprKind::Name(_) | ExprKind::Null | ExprKind::Continue(_) | ExprKind::Unit => {}
            ExprKind::Qualified(x, b, _) => {
                self.ty(x);
                self.bound(b);
            }
            // A closure (milestone J): its parameters' patterns and types,
            // its return type and its body.
            ExprKind::Closure(c) => {
                for (p, t) in &mut c.params {
                    self.pat(p);
                    if let Some(t) = t {
                        self.ty(t);
                    }
                }
                if let Some(t) = &mut c.ret {
                    self.ty(t);
                }
                self.expr(&mut c.body);
            }
            ExprKind::AddrOf(x) | ExprKind::Deref(x) | ExprKind::BoxNew(x) | ExprKind::Unary(_, x) => self.expr(x),
            ExprKind::Layout(_, t, _) => self.ty(t),
            ExprKind::Alloc(t, n) => {
                self.ty(t);
                if let Some(n) = n {
                    self.expr(n);
                }
            }
            ExprKind::StructLit { name, fields } => {
                let sp = name.span;
                self.path(&mut name.name, sp, "struct");
                fields.iter_mut().for_each(|(_, v)| self.expr(v));
            }
            ExprKind::ArrayLit(xs) | ExprKind::Tuple(xs) => xs.iter_mut().for_each(|x| self.expr(x)),
            ExprKind::Range(lo, hi, _) => {
                self.expr(lo);
                self.expr(hi);
            }
            ExprKind::ArrayRepeat(x, n) | ExprKind::Binary(_, x, n) | ExprKind::Index(x, n) => {
                self.expr(x);
                self.expr(n);
            }
            ExprKind::Cast(x, t) => {
                self.expr(x);
                self.ty(t);
            }
            // `util.max.<i64>` (milestone U).
            ExprKind::TypeArgs(x, ts) => {
                self.expr(x);
                ts.iter_mut().for_each(|t| self.ty(t));
            }
            ExprKind::Call(f, args) => {
                self.expr(f);
                args.iter_mut().for_each(|a| self.expr(a));
            }
            ExprKind::Field(base, f) => {
                // `m.x`, `m` a module this file uses: the key.
                if let ExprKind::Name(m) = &base.kind
                    && let Some((dep, _)) = self.mods.used(self.m, m)
                {
                    let mut key = format!("{m}.{}", f.name);
                    match dep {
                        Some(dep) => {
                            check_ref(self.mods, dep, m, &f.name, f.span, self.broken, self.diags);
                            key = self.mods.item_key(dep, &f.name);
                        }
                        None => self.broken.push(key.clone()),
                    }
                    let span = base.span.to(f.span);
                    *e = Expr { kind: ExprKind::Name(key), span };
                    return;
                }
                self.expr(base);
            }
            ExprKind::Slice(x, lo, hi, _) => {
                self.expr(x);
                if let Some(lo) = lo {
                    self.expr(lo);
                }
                if let Some(hi) = hi {
                    self.expr(hi);
                }
            }
            ExprKind::If(c, then, els) => {
                self.expr(c);
                self.block(then);
                if let Some(x) = els {
                    self.expr(x);
                }
            }
            ExprKind::While(_, c, b) => {
                self.expr(c);
                self.block(b);
            }
            ExprKind::Loop(_, b) | ExprKind::Block(b) | ExprKind::Critical(b) | ExprKind::Unsafe(b) | ExprKind::LabeledBlock(_, b) => self.block(b),
            ExprKind::For(_, p, it, b) => {
                self.pat(p);
                match it {
                    ForIter::Range(lo, hi, _, ops) => {
                        self.expr(lo);
                        self.expr(hi);
                        for op in ops {
                            if let RangeOp::StepBy(k, _) = op {
                                self.expr(k);
                            }
                        }
                    }
                    ForIter::Each(x) => self.expr(x),
                }
                self.block(b);
            }
            ExprKind::Match(x, arms, _) => {
                self.expr(x);
                for arm in arms {
                    for p in &mut arm.pats {
                        self.pat(p);
                    }
                    if let Some(g) = &mut arm.guard {
                        self.expr(g);
                    }
                    self.expr(&mut arm.body);
                }
            }
            ExprKind::Return(x) | ExprKind::Break(_, x) => {
                if let Some(x) = x {
                    self.expr(x);
                }
            }
            ExprKind::Try(x) => self.expr(x),
            ExprKind::IfLet(p, x, then, els) => {
                self.pat(p);
                self.expr(x);
                self.block(then);
                if let Some(e) = els {
                    self.expr(e);
                }
            }
            ExprKind::WhileLet(_, p, x, b) => {
                self.pat(p);
                self.expr(x);
                self.block(b);
            }
            ExprKind::WaitChange(w) => {
                self.expr(&mut w.reg);
                if let Some(f) = &mut w.from {
                    self.expr(f);
                }
                if let Some((t, _, b)) = &mut w.within {
                    self.expr(t);
                    if let Some(b) = b {
                        self.block(b);
                    }
                }
            }
        }
    }
}
