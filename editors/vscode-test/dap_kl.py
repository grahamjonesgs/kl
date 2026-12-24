#!/usr/bin/env python3
"""Drive lldb-dap with a debug configuration the Kl extension produced, as VS
Code would: launch or attach, a line breakpoint in a .kl file, the stack, the
locals with their children, next, disconnect.
usage: dap_kl.py CONFIG.json SOURCE LINE"""
import json, queue, subprocess, sys, threading
cfg = json.load(open(sys.argv[1])); SOURCE = sys.argv[2]; LINE = int(sys.argv[3])
proc = subprocess.Popen([cfg["debugAdapterExecutable"]], stdin=subprocess.PIPE, stdout=subprocess.PIPE)
msgs = queue.Queue(); seq = 0
def reader():
    f = proc.stdout
    while True:
        h = b""
        while not h.endswith(b"\r\n\r\n"):
            c = f.read(1)
            if not c: return
            h += c
        n = int([l for l in h.split(b"\r\n") if l.startswith(b"Content-Length")][0].split(b":")[1])
        msgs.put(json.loads(f.read(n)))
threading.Thread(target=reader, daemon=True).start()
def send(cmd, args=None):
    global seq; seq += 1
    b = json.dumps({"seq": seq, "type": "request", "command": cmd, "arguments": args or {}}).encode()
    proc.stdin.write(b"Content-Length: %d\r\n\r\n" % len(b) + b); proc.stdin.flush(); return seq
# Messages a wait passed over, for a later one: lldb-dap answers `launch` before
# or after its `initialized` event, as it happens.
kept = []
def wait(pred, timeout=60):
    for i, m in enumerate(kept):
        if pred(m): return kept.pop(i)
    while True:
        m = msgs.get(timeout=timeout)
        if pred(m): return m
        kept.append(m)
def request(cmd, args=None):
    s = send(cmd, args)
    return wait(lambda m: m.get("type") == "response" and m.get("request_seq") == s)
FAILS = []
def expect(c, what):
    print(("ok   " if c else "FAIL ") + what)
    if not c: FAILS.append(what)
request("initialize", {"clientID": "vscode", "adapterID": "lldb-dap", "linesStartAt1": True, "columnsStartAt1": True, "pathFormat": "path"})
args = {k: v for k, v in cfg.items() if k not in ("type", "request", "name", "debugAdapterExecutable", "klServerId")}
start = send(cfg["request"], args)
wait(lambda m: m.get("type") == "event" and m.get("event") == "initialized")
bp = request("setBreakpoints", {"source": {"path": SOURCE}, "breakpoints": [{"line": LINE}]})
expect(all(b.get("verified") for b in bp["body"]["breakpoints"]), "line breakpoint in the .kl file verified")
request("configurationDone")
r = wait(lambda m: m.get("type") == "response" and m.get("request_seq") == start)
expect(r.get("success"), "%s succeeded (%s)" % (cfg["request"], r.get("message")))
ev = wait(lambda m: m.get("type") == "event" and m.get("event") in ("stopped", "exited", "terminated"))
expect(ev["body"].get("reason") == "breakpoint", "stopped at the breakpoint (%s)" % ev["body"].get("reason"))
tid = ev["body"]["threadId"]
frames = request("stackTrace", {"threadId": tid, "levels": 5})["body"]["stackFrames"]
expect(frames[0].get("line") == LINE and frames[0].get("source", {}).get("path", "").endswith("locals.kl"), "top frame at locals.kl:%d (%s:%s)" % (LINE, frames[0].get("source", {}).get("path"), frames[0].get("line")))
vals = {}
for sc in request("scopes", {"frameId": frames[0]["id"]})["body"]["scopes"]:
    for v in request("variables", {"variablesReference": sc["variablesReference"]})["body"]["variables"]:
        vals[v["name"]] = v
        if v.get("variablesReference") and v["name"] in ("view", "shape", "p"):
            v["kids"] = [(k["name"], k["value"]) for k in request("variables", {"variablesReference": v["variablesReference"]})["body"]["variables"]]
print({k: (v["value"], v.get("kids")) for k, v in vals.items() if k in ("p", "c", "view", "shape", "s", "list", "name")})
expect(vals.get("s", {}).get("value") == '"hi 3"', "String s = \"hi 3\"")
expect(vals.get("name", {}).get("value") == '"kl"', "str name = \"kl\"")
expect(vals.get("c", {}).get("value") == "Green", "Color c = Green")
expect(vals.get("view", {}).get("kids") == [("[0]", "20"), ("[1]", "30")], "slice view's elements")
expect((vals.get("shape", {}).get("value") or "").startswith("Rect(6, 7)"), "tagged union shape = Rect(6, 7)")
expect(vals.get("p", {}).get("kids") == [("x", "3"), ("y", "-4")], "struct p = {x=3, y=-4}")
request("next", {"threadId": tid})
wait(lambda m: m.get("type") == "event" and m.get("event") == "stopped")
f2 = request("stackTrace", {"threadId": tid, "levels": 1})["body"]["stackFrames"][0]
expect(f2.get("line") == LINE + 1, "next went to line %d (%s)" % (LINE + 1, f2.get("line")))
request("disconnect", {"terminateDebuggee": True})
proc.wait(timeout=15)
sys.exit(1 if FAILS else 0)
