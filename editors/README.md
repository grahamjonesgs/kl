# Editor support for Kl

Syntax highlighting only (no language server).

- `vscode/`: a minimal VS Code extension (TextMate grammar and language
  configuration). Install: symlink or copy the folder into
  `~/.vscode/extensions/` (or `~/.vscode-server/extensions/` for
  Remote-SSH), then reload the window. See `vscode/README.md`.
- `vim/`: `syntax/kl.vim` and `ftdetect/kl.vim`. Install: copy them into
  `~/.vim/syntax/` and `~/.vim/ftdetect/`, or point a plugin manager at the
  `vim/` folder. See `vim/README.md`.

Both colour the keywords, the built-in types (`i8`..`u64`, `uN`, `bool`,
`str`, `String`, `[dyn]`), literals (with `_`, `0x`, `0b`, `0o`, escapes),
`//`, `///` and nestable `/* */` comments, the built-in functions
(`print`, `alloc`, `free`, `append`, `panic`, `take`, `swap`, `clone`), the
ownership words (`box`, `unsafe`, and `raw` after `*` or `[]`), and the
hardware syntax:
`device`, `reg` with its access modes and attributes, bit fields,
`interrupt`, `shared`, `every`, `critical` and `wait until`. The contextual
words are coloured only where they are syntax, so they stay ordinary names
elsewhere.
