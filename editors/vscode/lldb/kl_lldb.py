"""lldb formatters for Kl programs built with `klc build -g`.

    (lldb) command script import /path/to/kl_lldb.py

The VS Code extension loads this for every Kl debug session. It shows
- `str` and `String` as their text (`"hello"`), not a C string that runs
  past the end;
- slices (`[]T`, `[]const T`, `box []T`, `[]raw T`) and `[dyn]T` with
  their elements as children (`[0]`, `[1]`, ...), and a `len=N` summary;
- a tagged union as its active variant: `Rect(6, 7)`, with that variant's
  values as children; `Option` and `Result` are tagged unions too, so they
  show as `Some(3)`, `None`, `Ok("hi")`, `Err(Bad)` (each instantiation is
  its own type, named as written: `Option<i64>`, `Result<i64, text.ParseError>`);
- a tuple as `(1, "a")` (its elements are `_0`, `_1`, ...: `t._0`);
- a range (`Range<i64>`, `RangeInclusive<u8>`) as Kl prints it, `0..10`,
  `0..=255` (milestone Q2; its fields `start` and `end` are its children);
- `u8` and `i8` as numbers, not characters;
- `f64` as Kl prints it inside a value (Rust's `{:?}`): the shortest text
  that reads back, `2.0`, `0.1`, `1e300`, `NaN`, `inf` (milestone N).

klc's debug information (src/debuginfo.rs) describes `str` and slices as
structs `{ ptr, len }`, `[dyn]T` and String as `{ ptr, len, cap }`, and a
tagged union as `{ tag, payload }` with a union member per variant.
"""

import struct

import lldb

CATEGORY = "kl"
# At most this many elements are shown, and this many bytes of text.
MAX_ELEMS = 1000
MAX_TEXT = 4096


def _int(v, name):
    c = v.GetChildMemberWithName(name)
    return c.GetValueAsSigned(0) if c.IsValid() else 0


def _quote(data):
    out = []
    for b in data:
        if b == 0x22:
            out.append('\\"')
        elif b == 0x5C:
            out.append("\\\\")
        elif b == 0x0A:
            out.append("\\n")
        elif b == 0x09:
            out.append("\\t")
        elif 0x20 <= b < 0x7F:
            out.append(chr(b))
        else:
            out.append("\\x%02x" % b)
    return '"' + "".join(out) + '"'


def f64_text(x):
    """An f64 as Rust's `{:?}` (and Kl inside a value) writes it. Python's
    repr is the same shortest round-trip text with the same thresholds for
    the exponent (below 1e-4, from 1e16), but writes it `1e+16`, `1e-05`."""
    if x != x:
        return "NaN"
    r = repr(x)
    if "e" in r:
        mant, exp = r.split("e")
        return mant + "e" + str(int(exp))
    return r


def f64_summary(valobj, internal_dict, options=None):
    """`f64`: from its eight bytes."""
    err = lldb.SBError()
    bits = valobj.GetData().GetUnsignedInt64(err, 0)
    if err.Fail():
        return None
    return f64_text(struct.unpack("<d", struct.pack("<Q", bits))[0])


def text_summary(valobj, internal_dict, options=None):
    """`str` and String: the bytes ptr[0..len] as a string."""
    v = valobj.GetNonSyntheticValue()
    n = _int(v, "len")
    if n == 0:
        return '""'
    if n < 0:
        return "<bad length %d>" % n
    ptr = v.GetChildMemberWithName("ptr").GetValueAsUnsigned(0)
    if ptr == 0:
        return "<null, len=%d>" % n
    err = lldb.SBError()
    data = v.GetProcess().ReadMemory(ptr, min(n, MAX_TEXT), err)
    if not err.Success():
        return "<unreadable, len=%d>" % n
    s = _quote(bytearray(data))
    return s + ("..." if n > MAX_TEXT else "")


def seq_summary(valobj, internal_dict, options=None):
    v = valobj.GetNonSyntheticValue()
    cap = v.GetChildMemberWithName("cap")
    if cap.IsValid():
        return "len=%d cap=%d" % (_int(v, "len"), cap.GetValueAsSigned(0))
    return "len=%d" % _int(v, "len")


class SeqSynth:
    """A slice or `[dyn]T`: its elements ptr[0..len]."""

    def __init__(self, valobj, internal_dict):
        self.valobj = valobj
        self.update()

    def update(self):
        self.n = 0
        self.ptr = None
        ptr = self.valobj.GetChildMemberWithName("ptr")
        if not ptr.IsValid():
            return False
        self.ptr = ptr
        self.elem = ptr.GetType().GetPointeeType()
        self.size = self.elem.GetByteSize()
        n = _int(self.valobj, "len")
        self.n = max(0, min(n, MAX_ELEMS)) if ptr.GetValueAsUnsigned(0) else 0
        return False

    def num_children(self):
        return self.n

    def has_children(self):
        return True

    def get_child_index(self, name):
        try:
            return int(name.lstrip("[").rstrip("]"))
        except ValueError:
            return -1

    def get_child_at_index(self, i):
        if i < 0 or i >= self.n:
            return None
        addr = self.ptr.GetValueAsUnsigned(0) + i * self.size
        return self.valobj.CreateValueFromAddress("[%d]" % i, addr, self.elem)


def is_tagged(sbtype, internal_dict):
    """A Kl tagged union: a struct of a `tag` enumeration and a `payload`
    union."""
    t = sbtype.GetCanonicalType()
    if t.GetTypeClass() != lldb.eTypeClassStruct or t.GetNumberOfFields() != 2:
        return False
    tag, payload = t.GetFieldAtIndex(0), t.GetFieldAtIndex(1)
    return (
        tag.GetName() == "tag"
        and payload.GetName() == "payload"
        and tag.GetType().GetCanonicalType().GetTypeClass() == lldb.eTypeClassEnumeration
        and payload.GetType().GetCanonicalType().GetTypeClass() == lldb.eTypeClassUnion
    )


def _active(v):
    """The variant's name and its values' struct (None if it has none)."""
    v = v.GetNonSyntheticValue()
    name = v.GetChildMemberWithName("tag").GetValue()
    payload = v.GetChildMemberWithName("payload")
    fields = payload.GetChildMemberWithName(name) if name else None
    return name, (fields if fields is not None and fields.IsValid() else None)


def tagged_summary(valobj, internal_dict, options=None):
    name, fields = _active(valobj)
    if name is None:
        return "<bad tag>"
    if fields is None:
        return name
    parts = []
    for i in range(fields.GetNumChildren()):
        c = fields.GetChildAtIndex(i)
        if c.GetTypeName() == "()":
            parts.append("()")  # `Ok(())` (milestone S)
            continue
        parts.append(c.GetSummary() or c.GetValue() or "{...}")
    return "%s(%s)" % (name, ", ".join(parts))


def tuple_summary(valobj, internal_dict, options=None):
    """A tuple (milestone Q), named as written, `(i64, str)`: its elements
    in parentheses, `(1, "a")`; one element is `(1,)`."""
    v = valobj.GetNonSyntheticValue()
    parts = []
    for i in range(v.GetNumChildren()):
        c = v.GetChildAtIndex(i)
        parts.append(c.GetSummary() or c.GetValue() or "{...}")
    if len(parts) == 1:
        return "(%s,)" % parts[0]
    return "(%s)" % ", ".join(parts)


def closure_summary(valobj, internal_dict, options=None):
    """A closure (milestone J), `{closure@main.kl:12:15}`: its captures by
    name, a viewed one as `&` and what it views, `n=&16 limit=3`."""
    v = valobj.GetNonSyntheticValue()
    parts = []
    for i in range(v.GetNumChildren()):
        c = v.GetChildAtIndex(i)
        if c.GetType().IsPointerType():
            t = c.Dereference()
            shown = "&" + (t.GetSummary() or t.GetValue() or "{...}")
        else:
            shown = c.GetSummary() or c.GetValue() or "{...}"
        parts.append("%s=%s" % (c.GetName(), shown))
    return " ".join([v.GetTypeName()] + parts)


def range_summary(valobj, internal_dict, options=None):
    """A range (milestone Q2), `Range<T>` or `RangeInclusive<T>`: a struct
    of its `start` and `end`, shown as Kl prints it, `0..10`, `0..=10`."""
    v = valobj.GetNonSyntheticValue()
    sep = "..=" if v.GetTypeName().startswith("RangeInclusive<") else ".."
    ends = []
    for n in ("start", "end"):
        c = v.GetChildMemberWithName(n)
        ends.append((c.GetValue() or "?") if c.IsValid() else "?")
    return ends[0] + sep + ends[1]


class TaggedSynth:
    """A tagged union: the active variant's values."""

    def __init__(self, valobj, internal_dict):
        self.valobj = valobj
        self.update()

    def update(self):
        _, self.fields = _active(self.valobj)
        return False

    def num_children(self):
        return self.fields.GetNumChildren() if self.fields else 0

    def has_children(self):
        return self.num_children() > 0

    def get_child_index(self, name):
        return self.fields.GetIndexOfChildWithName(name) if self.fields else -1

    def get_child_at_index(self, i):
        return self.fields.GetChildAtIndex(i) if self.fields else None


def _dyn_value(valobj):
    """The value behind a trait object (milestone Y, plan §36.6.8, YD43):
    the vtable word's symbol, the DWARF variable of that name, its type's
    `concrete` member's element type, and the data pointer read as one.
    None for a null one; the string "nodebug" without the information."""
    v = valobj.GetNonSyntheticValue()
    vt = v.GetChildMemberWithName("vtable").GetValueAsUnsigned(0)
    data = v.GetChildMemberWithName("pointer").GetValueAsUnsigned(0)
    if vt == 0:
        return None
    target = valobj.GetTarget()
    sym = target.ResolveLoadAddress(vt).GetSymbol()
    if not sym.IsValid():
        return "nodebug"
    var = target.FindFirstGlobalVariable(sym.GetName())
    if not var.IsValid():
        return "nodebug"
    conc = var.GetType().GetFieldAtIndex(var.GetType().GetNumberOfFields() - 1)
    if not conc.IsValid() or conc.GetName() != "concrete":
        return "nodebug"
    t = conc.GetType().GetArrayElementType()
    return valobj.CreateValueFromAddress("*", data, t)


def dyn_summary(valobj, internal_dict, options=None):
    """A trait object, `box dyn Shape`: the value behind it (`Sq { side:
    3 }`), `null`, or `<dyn Shape>` without debug information."""
    x = _dyn_value(valobj)
    if x is None:
        return "null"
    if isinstance(x, str):
        name = valobj.GetTypeName()
        return "<" + name[name.index("dyn "):] + ">"
    return x.GetSummary() or x.GetValue() or x.GetTypeName()


class DynSynth:
    """A trait object: the children of the value behind it."""

    def __init__(self, valobj, internal_dict):
        self.valobj = valobj
        self.update()

    def update(self):
        x = _dyn_value(self.valobj)
        self.x = None if x is None or isinstance(x, str) else x
        return False

    def num_children(self):
        return self.x.GetNumChildren() if self.x else 0

    def has_children(self):
        return self.num_children() > 0

    def get_child_index(self, name):
        return self.x.GetIndexOfChildWithName(name) if self.x else -1

    def get_child_at_index(self, i):
        return self.x.GetChildAtIndex(i) if self.x else None


def fixed_text(bits):
    """A `fixed.Fixed` (milestone I) as lib/fixed.kl's `Display` writes it:
    the shortest decimal that reads back as the same number."""
    v = bits
    out = ""
    if v < 0:
        out = "-"
        v = -v
    whole, frac = v >> 16, v & 0xFFFF
    out += str(whole)
    if frac == 0:
        return out
    scale, digits = 10, 1
    while digits < 5:
        d = (frac * scale * 2 + 65536) // (65536 * 2)
        if d < scale and (d * 65536 * 2 + scale) // (scale * 2) == frac:
            break
        scale *= 10
        digits += 1
    d = (frac * scale * 2 + 65536) // (65536 * 2)
    return out + "." + str(d).rjust(digits, "0").rstrip("0")


def fixed_summary(valobj, internal_dict, options=None):
    """`fixed.Fixed`: its decimal value beside its bits, `1.5 (bits 98304)`."""
    b = valobj.GetChildMemberWithName("bits")
    if not b.IsValid():
        return None
    bits = b.GetValueAsSigned()
    return "%s (bits %d)" % (fixed_text(bits), bits)


def __lldb_init_module(debugger, internal_dict):
    m = __name__
    cmds = [
        'type summary add -w %s -F %s.text_summary -x "^(str|String)$"' % (CATEGORY, m),
        'type summary add -e -w %s -F %s.seq_summary -x "^(box )?\\[\\](const |raw )?.+$"' % (CATEGORY, m),
        'type summary add -e -w %s -F %s.seq_summary -x "^\\[dyn\\].+$"' % (CATEGORY, m),
        'type synthetic add -w %s -l %s.SeqSynth -x "^(box )?\\[\\](const |raw )?.+$"' % (CATEGORY, m),
        'type synthetic add -w %s -l %s.SeqSynth -x "^\\[dyn\\].+$"' % (CATEGORY, m),
        "type summary add -e -w %s -F %s.tagged_summary --recognizer-function %s.is_tagged" % (CATEGORY, m, m),
        "type synthetic add -w %s -l %s.TaggedSynth --recognizer-function %s.is_tagged" % (CATEGORY, m, m),
        'type summary add -e -w %s -F %s.tuple_summary -x "^\\(.+\\)$"' % (CATEGORY, m),
        'type summary add -e -w %s -F %s.closure_summary -x "^\\{closure@.+\\}(<.*>)?$"' % (CATEGORY, m),
        'type summary add -e -w %s -F %s.range_summary -x "^Range(Inclusive)?<[iu](8|16|32|64)>$"' % (CATEGORY, m),
        'type summary add -e -w %s -F %s.dyn_summary -x "^(box |\\*const |\\*)dyn .+$"' % (CATEGORY, m),
        'type synthetic add -w %s -l %s.DynSynth -x "^(box |\\*const |\\*)dyn .+$"' % (CATEGORY, m),
        "type summary add -v -w %s -F %s.f64_summary f64" % (CATEGORY, m),
        "type summary add -e -w %s -F %s.fixed_summary fixed.Fixed" % (CATEGORY, m),
        "type format add -p -r -w %s -f decimal i8" % CATEGORY,
        "type format add -p -r -w %s -f unsigned u8" % CATEGORY,
        "type category enable %s" % CATEGORY,
        # Milestone A (AD39): `step` at a closing brace that drops doesn't
        # stop in klc's drop helpers (`drop<T>`, no source line): it stops in
        # the `Drop` of a local whose own type has one, but may step over
        # one run for a part (a field, an element); a breakpoint on it
        # (`b Drop<Lock>.drop`) always stops (guide chapter 22).
        'settings set target.process.thread.step-avoid-regexp "^(std::|drop<)"',
    ]
    for c in cmds:
        debugger.HandleCommand(c)
