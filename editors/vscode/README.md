# Kl for VS Code

Syntax highlighting for `.kl` files: a TextMate grammar and a language
configuration (comments, brackets, auto-closing pairs). No build step.

## Install

Copy or symlink this folder into the extensions directory, then reload the
window (Command Palette: "Developer: Reload Window").

```
ln -s "$(pwd)" ~/.vscode/extensions/local.kl-language-0.1.0          # local VS Code
ln -s "$(pwd)" ~/.vscode-server/extensions/local.kl-language-0.1.0   # Remote-SSH
```

(Run from this directory; use `cp -r` instead of `ln -s` to copy.) With
Remote-SSH the extension must be in the remote machine's
`~/.vscode-server/extensions/`.
