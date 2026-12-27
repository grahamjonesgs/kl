" Vim syntax file
" Language: Kl (KlaussCPU)

if exists("b:current_syntax")
  finish
endif

syn case match

" Operators (first, so that comments and literals defined later win)
syn match klOperator "@"
syn match klOperator "->\|=>\|\.\.=\?\|&&\|||\|<<=\|>>=\|[-+*/%&|^<>!=]=\?\|<<\|>>"

" Comments: // and /// line comments, nestable /* */
syn keyword klTodo contained TODO FIXME XXX NOTE
syn match   klLineComment "//.*$" contains=klTodo,@Spell
syn match   klDocComment  "///.*$" contains=klTodo,@Spell
syn region  klBlockComment start="/\*" end="\*/" contains=klBlockComment,klTodo,@Spell

" Literals
syn match klEscapeBad contained "\\."
syn match klEscape contained "\\\([nrt0\\'"]\|x\x\x\)"
syn region klString start=+"+ end=+"+ contains=klEscape,klEscapeBad
syn match klChar "'\(\\\([nrt0\\'"]\|x\x\x\)\|[^\\'\n]\)'" contains=klEscape
" A lifetime (`*'a const T`, `str<'a>`, `'static`, a view struct's mark
" `struct Lexer<'a>`; milestones V-b, LT1): ' and a name not followed by a
" closing ' ('a' is a character). A loop label (milestone LT3a tells them
" apart): after `break` or `continue`, or before `: loop`, `: while`,
" `: for` or `: {`.
syn match klLifetime "'\h\w*\>\('\)\@!"
syn match klLabel "\(\<\(break\|continue\)\s\+\)\@<='\h\w*\>\('\)\@!"
syn match klLabel "'\h\w*\>\('\)\@!\ze\s*:\s*\(\<\(loop\|while\|for\)\>\|{\)"
syn match klNumber "\<0[xX][0-9A-Fa-f_]\+\>"
syn match klNumber "\<0[bB][01_]\+\>"
syn match klNumber "\<0[oO][0-7_]\+\>"
syn match klNumber "\<[0-9][0-9_]*\>"
" f64 literals (milestone N): 1.5, 1e-3, 2.5E10.
syn match klNumber "\.\@<!\<[0-9][0-9_]*\(\.[0-9][0-9_]*\([eE][+-]\=_*[0-9][0-9_]*\)\=\|[eE][+-]\=_*[0-9][0-9_]*\)\>"

" Keywords
syn keyword klConditional if else match
" `if let` and `while let` (`let` stays a keyword after them)
syn keyword klRepeat      while loop for in
syn keyword klStatement   return break continue defer
syn keyword klOperatorWord as
syn keyword klBoolean     true false
syn keyword klNull        null
syn keyword klStorage     let var
syn keyword klStorageMod  const box
" `raw` is a word only after `*` or `[]` in a type
syn match   klStorageMod  "\(\*\|\[\s*\]\)\s*\zsraw\>"
syn keyword klStatement   unsafe
syn keyword klBuiltin     print eprint alloc free drop forget append panic take swap clone format assert assert_eq assert_ne
" Milestone H: layout queries, atomic operations, and attributes `#[...]`
syn keyword klBuiltin     size_of align_of offset_of
syn match   klBuiltin     "\.\s*\zs\(load\|store\|swap\|compare_exchange\|fetch_\(add\|sub\|and\|or\|xor\|max\|min\)\)\ze\s*("
" `#[unsafe(link_section = ".x")]`: an unsafe attribute, as Rust 2024's
syn keyword klAttrUnsafe  unsafe contained
" `#[derive(PartialOrd, Ord)]` (milestone W): derive, and the traits it names
syn keyword klAttrDerive  derive contained
syn match   klAttrTrait   "\<\(Copy\|Clone\|PartialEq\|Eq\|PartialOrd\|Ord\|Debug\|Display\|Drop\)\>" contained
syn region  klAttribute   start="#\[" end="\]" contains=klString,klNumber,klAttrUnsafe,klAttrDerive,klAttrTrait
syn match   klType        "\<\(i\(8\|16\|32\|64\)\|u\([1-9]\|[1-5][0-9]\|6[0-4]\)\|f64\|bool\|str\|String\|Option\|Result\|Range\|RangeInclusive\)\>"
" The bounds of type parameters (milestone U), coloured as types.
syn match   klType        "\<\(Copy\|Clone\|PartialEq\|Eq\|PartialOrd\|Ord\|Debug\|Display\|Drop\|Formatter\)\>"
" Milestone I: the conversion traits and Iterator of the prelude (and
" milestone E's FromIterator and DoubleEndedIterator)
syn match   klType        "\<\(From\|Into\|TryFrom\|TryInto\|Iterator\|FromIterator\|DoubleEndedIterator\)\>"
" Milestone J: the `Fn` traits of the prelude
syn match   klType        "\<\(Fn\|FnMut\|FnOnce\)\>"
syn match   klType        "\[\s*dyn\s*\]"
" Milestone Y: `dyn` before a trait's name (a trait object)
syn match   klStorageMod  "\<dyn\>\ze\s\+\(where\>\)\@![A-Za-z_]"

" Declarations
syn match klTypeName "\<[A-Z]\w*\>"
" Option's and Result's variants, written bare; `x?` returns early
syn keyword klVariant Some None Ok Err
syn match klOperator "?"
" (a lookbehind: `\zs` after `fn` lost to the keyword at the same place, so a
" generic function's name `max` of `fn max<T>(` was never coloured)
syn match klFnDecl   "\(\<fn\s\+\)\@<=\h\w*"
syn keyword klDeclKw fn
syn match klTypeDecl "\<\(struct\|enum\)\>\s\+\zs\h\w*"
syn keyword klDeclKw struct enum
" union (a contextual word: only before a name)
syn match klDeclKw "\<union\ze\s\+\h"
syn match klTypeDecl "\<union\>\s\+\zs\h\w*"
syn match klTypeDecl "\<device\>\s\+\zs\h\w*"
syn keyword klDeclKw device
" `device type Name` (`type` is a word of its own only here)
syn match klDeclKw "\<device\s\+type\ze\s\+\h"
syn match klTypeDecl "\<device\s\+type\s\+\zs\h\w*"
syn match klCall     "\<[a-z_]\w*\ze\s*("
syn match klProp     "\.\s*\zs[a-z_]\w*"
syn match klVariant  "\(\<[A-Z]\w*\.\)\@<=[A-Z]\w*\>"
syn match klCall     "\.\s*\zs[a-z_]\w*\ze\s*("
" `max.<i64>(1, 2)` and `s.map_a.<String>(f)`: a call with written type arguments
syn match klCall     "\<[a-z_]\w*\ze\s*\.\s*<[^()]*>\s*("
syn match klCall     "\.\s*\zs[a-z_]\w*\ze\s*\.\s*<[^()]*>\s*("

" Contextual words (only highlighted where they are syntax)
syn match klContext "\<shared\ze\s\+\(var\|queue\)\>"
syn match klContext "\<\(shared\s\+\)\@<=queue\ze\s\+\h"
" Milestone J: `move` before a closure's `|` or `||` (a value named `move` before `|`
" is coloured so too: no pattern tells them apart)
syn match klContext "\<move\ze\s*|"
syn match klContext "\<wait\ze\s\+until\>"
" A register's rule: `when COND [keeps]`
syn match klContext "\<when\ze\s\+\(\(as\|in\|else\|within\|ms\|s\)\>\)\@!\(!=\@!\|[(A-Za-z_]\)"
syn match klAttr    "\(\<when\>[^;{]*\s\)\@<=keeps\ze\s*[;{]"
" `wait QUEUE`, `wait DEV.REG` (a name follows, not an operator's word)
syn match klContext "\<wait\ze\s\+\(\(until\|change\|as\|in\|else\|within\|ms\|s\)\>\)\@!\h"
syn match klContext "\<\(wait\s\+\)\@<=until\>"
" `wait 500 ms`, `wait (n * 2) ms`
syn match klContext "\<wait\ze\s\+[0-9]"
syn match klContext "\<wait\ze\s\+([^;]*)\s*m\?s\>"
syn match klContext "\(\<wait\s[^;{}]*[0-9A-Za-z_)\]]\s*\)\@<=\<m\?s\ze\s*[;})]"
" Tasks (TK2): `task NAME {` at a line's start, `run;` and `run a, m.b;` as statements
syn match klContext "\(^\s*\(pub\s\+\)\?\)\@<=task\ze\s\+\h\w*\s*{"
syn match klFnDecl "\(^\s*\(pub\s\+\)\?task\s\+\)\@<=\h\w*\ze\s*{"
syn match klContext "\(\(^\|[;{}]\)\s*\)\@<=run\ze\s*;"
syn match klContext "\(\(^\|[;{}]\)\s*\)\@<=run\ze\s\+\(\(as\|in\)\>\)\@!\h[A-Za-z0-9_., ]*;"
syn match klContext "\<every\ze\s\+[0-9]"
syn match klContext "\<\(every\s\+[0-9][0-9_]*\s*\)\@<=m\?s\>"
" A time given to a function: `mock.run_for(20 ms)`, `mock.after((i * 10) ms, ...)`
syn match klContext "\(\(\<[0-9][0-9_]*\|)\)\s\+\)\@<=\(us\|ms\|s\)\ze\s*[,)]"
syn match klContext "\<critical\ze\s*{"
syn match klContext "\<use\ze\s\+\h"
" Folders (MF1): `use super.util;`, `use super.super.geo.shapes;` (`super` a word only there)
syn match klContext "\(\<use\s\+\)\@<=\(super\s*\.\s*\)\+"
" P8b: `part NAME;` and `part of NAME;`, words only there (at a line's start)
syn match klContext "^\s*\zspart\ze\s\+\h\w*\s*;"
syn match klContext "^\s*\zspart\ze\s\+of\s\+\h\w*\s*;"
syn match klContext "^\s*part\s\+\zsof\ze\s\+\h\w*\s*;"
syn match klContext "\<pub\ze\s\+\(fn\|struct\|enum\|union\|let\|var\|shared\|extern\|export\|unsafe\|trait\|task\)\>"
" pub before a struct's or union's field (PF1): `pub x: i64` (a field named pub, `pub: i64`, is plain)
syn match klContext "\<pub\ze\s\+\h\w*\s*:"
" impl Type { ... }: a type's methods; self, a method's receiver; a
" generic impl<T> Type<T> (milestone U)
syn match klContext "\<impl\ze\s\+\h"
syn match klContext "\<impl\ze\s*<"
syn match klTypeDecl "\<impl\>\s\+\zs\h\w*"
syn match klTypeDecl "\(\<impl\s*<[^>]*>\s*\)\@<=\h\w*"
" trait Name: A + B { ... } (milestone W): a contextual word, only before a
" name; the trait's name is a type's declaration. `impl<T: Shape> Shape for
" Stack<T>` and `impl Shape for i64` colour `impl` and `for` (a keyword) as
" above; the trait named after `impl` is a declaration-coloured name too.
" (Not a variable's `for trait in xs`, `trait as u8`.)
syn match klContext "\<trait\ze\s\+\(\(in\|as\)\>\)\@!\h"
syn match klTypeDecl "\<trait\>\s\+\zs\(\(in\|as\)\>\)\@!\h\w*"
" Milestone I: `where` after a signature or an `impl` header (rustfmt puts it
" on a line of its own), `type Item;` and `type Item = u64;` inside a trait or
" an `impl` (a contextual word, only at the start of an item before a name and
" `;`, `:` or `=`); `let` there is already a keyword.
" `where` is the word before a predicate (`where T: Copy`, `-> T where T:
" Copy {`, `impl Tr for V where T: Copy`, `where Self.Item: Ord`) or at a
" line's end; not a variable's `where += 1`, `where[0]`, `for where in`.
syn match klContext "\<where\ze\s\+\(\(as\|in\)\>\)\@!\h\w*\s*[:<.]"
syn match klContext "\<where\ze\s*$"
" ... or a predicate on a type that starts otherwise: `<T as Tr>.Item:`,
" `[4]T:`, `*const T:`.
syn match klContext "\<where\ze\s\+<\s*\h[^>]*\sas\s"
syn match klContext "\<where\ze\s\+\[\d*\]"
syn match klContext "\<where\ze\s\+\*\(\(const\|raw\)\s\+\)\=\h"
syn match klContext "^\s*\(pub\s\+\)\=\zstype\ze\s\+\h\w*\s*[:;=]"
syn match klTypeDecl "\(^\s*\(pub\s\+\)\=type\s\+\)\@<=\h\w*"
syn keyword klSelf self
" extern fn (a C function), export fn (C calls it); test fn (`klc test`);
" extern let and extern var (a C global)
syn match klContext "\<\(extern\|export\|test\)\ze\s\+fn\>"
syn match klContext "\<extern\ze\s\+\(let\|var\)\>"
syn match klContext "\<interrupt\ze\s\+\h"
syn match klContext "\<at\ze\s\+0[xX]\|\<at\ze\s\+[0-9]"
syn match klContext "\<ack\ze\s\+\h\w*\s*\."

" Hardware: reg NAME : MODE type, MODE type @ OFFSET attrs { fields }
syn match klRegDecl "\<reg\>" nextgroup=klRegName skipwhite
syn match klRegName contained "\h\w*"
syn match klAccess  "\(:\s*\|,\s*\)\@<=\(RW\|R\|W\)\>"
syn match klAttr    "\(@\s*\(0[xX][0-9A-Fa-f_]\+\|[0-9][0-9_]*\)\(\s\+\(consuming\|trigger\|shadowed\|linux\|waitable\)\)*\s\+\)\@<=\(consuming\|trigger\|shadowed\|linux\|waitable\)\>"
syn match klAttr    "\(@\s*\(0[xX][0-9A-Fa-f_]\+\|[0-9][0-9_]*\)\s\+\)\@<=\(consuming\|trigger\|shadowed\|linux\|waitable\)\>"
syn match klAttr    "\(\<\(consuming\|trigger\|shadowed\|linux\|waitable\)\s\+\)\@<=\(consuming\|trigger\|shadowed\|linux\|waitable\)\>"
syn match klFieldKw "\(:\s*\)\@<=bits\?\ze\s\+[0-9]"
syn match klField   "\<\h\w*\ze\s*:\s*bits\?\s\+[0-9]"
" a C bitfield in a struct or union: `name: T bits N`
syn match klFieldKw "\(\w\s\+\)\@<=bits\ze\s\+[0-9]"


" Links
hi def link klTodo          Todo
hi def link klLineComment   Comment
hi def link klDocComment    SpecialComment
hi def link klBlockComment  Comment
hi def link klString        String
hi def link klChar          Character
hi def link klLabel         Label
hi def link klLifetime      StorageClass
hi def link klEscape        SpecialChar
hi def link klEscapeBad     Error
hi def link klNumber        Number
hi def link klConditional   Conditional
hi def link klRepeat        Repeat
hi def link klStatement     Statement
hi def link klOperatorWord  Operator
hi def link klBoolean       Boolean
hi def link klNull          Constant
hi def link klStorage       StorageClass
hi def link klStorageMod    StorageClass
hi def link klBuiltin       Function
hi def link klType          Type
hi def link klAttrDerive    Function
hi def link klAttrTrait     Type
hi def link klDeclKw        Structure
hi def link klFnDecl        Function
hi def link klTypeDecl      Type
hi def link klSelf          Special
hi def link klAttribute     PreProc
hi def link klAttrUnsafe    Statement
hi def link klCall          Function
hi def link klTypeName      Type
hi def link klVariant       Constant
hi def link klProp          Identifier
hi def link klContext       Keyword
hi def link klRegDecl       Structure
hi def link klRegName       Identifier
hi def link klAccess        StorageClass
hi def link klAttr          StorageClass
hi def link klFieldKw       StorageClass
hi def link klField         Identifier
hi def link klOperator      Operator

let b:current_syntax = "kl"
