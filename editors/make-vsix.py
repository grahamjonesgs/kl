#!/usr/bin/env python3
"""Package editors/vscode as a .vsix, without node or vsce.

    editors/make-vsix.py OUT.vsix [--klc PATH]

A .vsix is a zip: extension.vsixmanifest, [Content_Types].xml, and the
extension's files under extension/. VS Code (1.75 and later) loads only the
extensions recorded in its extensions.json, which `code --install-extension
OUT.vsix` (or "Extensions: Install from VSIX...") updates; a folder copied
into ~/.vscode/extensions by hand is marked obsolete and ignored.

--klc records this checkout's klc in kl-install.json, for when kl.klcPath is
the default and there is no klc on PATH.
"""
import json
import os
import sys
import zipfile
from xml.sax.saxutils import escape

SRC = os.path.join(os.path.dirname(os.path.abspath(__file__)), "vscode")

TYPES = {
    ".json": "application/json",
    ".js": "application/javascript",
    ".md": "text/markdown",
    ".png": "image/png",
    ".py": "text/x-python",
    ".txt": "text/plain",
    ".vsixmanifest": "text/xml",
}


def main(argv):
    if len(argv) not in (2, 4) or (len(argv) == 4 and argv[2] != "--klc"):
        print(__doc__.strip().splitlines()[2].strip(), file=sys.stderr)
        return 2
    out = argv[1]
    klc = argv[3] if len(argv) == 4 else None
    pkg = json.load(open(os.path.join(SRC, "package.json")))

    files = []
    for root, dirs, names in os.walk(SRC):
        dirs[:] = sorted(d for d in dirs if d not in ("node_modules", "__pycache__") and not d.startswith("."))
        for n in sorted(names):
            if n.startswith(".") or n == "kl-install.json":
                continue
            full = os.path.join(root, n)
            files.append((full, os.path.relpath(full, SRC).replace(os.sep, "/")))

    exts = {".vsixmanifest"}
    for _, rel in files:
        e = os.path.splitext(rel)[1].lower()
        if e not in TYPES:
            print(f"make-vsix: no content type for {rel}", file=sys.stderr)
            return 1
        exts.add(e)
    types = "".join(f'<Default Extension="{e}" ContentType="{TYPES[e]}"/>' for e in sorted(exts))
    content_types = ('<?xml version="1.0" encoding="utf-8"?>\n'
                     f'<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">{types}</Types>\n')

    cats = ",".join(pkg.get("categories", []))
    icon_asset = ""
    if pkg.get("icon"):
        if not os.path.isfile(os.path.join(SRC, pkg["icon"])):
            print(f"make-vsix: no icon {pkg['icon']}", file=sys.stderr)
            return 1
        icon_asset = (f'\n    <Asset Type="Microsoft.VisualStudio.Services.Icons.Default" '
                      f'Path="extension/{escape(pkg["icon"])}" Addressable="true" />')
    manifest = f"""<?xml version="1.0" encoding="utf-8"?>
<PackageManifest Version="2.0.0" xmlns="http://schemas.microsoft.com/developer/vsx-schema/2011" xmlns:d="http://schemas.microsoft.com/developer/vsx-schema-design/2011">
  <Metadata>
    <Identity Language="en-US" Id="{escape(pkg['name'])}" Version="{escape(pkg['version'])}" Publisher="{escape(pkg['publisher'])}" />
    <DisplayName>{escape(pkg.get('displayName', pkg['name']))}</DisplayName>
    <Description xml:space="preserve">{escape(pkg.get('description', ''))}</Description>
    <Categories>{escape(cats)}</Categories>
    <Properties>
      <Property Id="Microsoft.VisualStudio.Code.Engine" Value="{escape(pkg['engines']['vscode'])}" />
    </Properties>
  </Metadata>
  <Installation>
    <InstallationTarget Id="Microsoft.VisualStudio.Code" />
  </Installation>
  <Dependencies />
  <Assets>
    <Asset Type="Microsoft.VisualStudio.Code.Manifest" Path="extension/package.json" Addressable="true" />{icon_asset}
  </Assets>
</PackageManifest>
"""
    tmp = out + ".part"
    with zipfile.ZipFile(tmp, "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr("[Content_Types].xml", content_types)
        z.writestr("extension.vsixmanifest", manifest)
        for full, rel in files:
            z.write(full, "extension/" + rel)
        if klc:
            z.writestr("extension/kl-install.json", json.dumps({"klc": klc}) + "\n")
    os.replace(tmp, out)
    print(f"{out}: {pkg['publisher']}.{pkg['name']} {pkg['version']}, {len(files)} files")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
