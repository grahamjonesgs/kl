// gjs syntax check: compile each file as a CommonJS module body without running it.
const ByteArray = imports.byteArray;
const GLib = imports.gi.GLib;
let bad = 0;
for (const f of ARGV) {
  const [ok, bytes] = GLib.file_get_contents(f);
  const src = ByteArray.toString(bytes);
  try {
    new Function('require', 'module', 'exports', '__dirname', '__filename', src);
    print('ok   ' + f);
  } catch (e) {
    bad++;
    print('FAIL ' + f + ': ' + e);
  }
}
if (bad) imports.system.exit(1);
