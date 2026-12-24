# Editor support for Kl

- `vscode/`: a VS Code extension: highlighting, a client for klc's language
  server (`klc lsp`: diagnostics, hover, go to definition, references,
  completion, outline, formatting with `klc fmt`), a target picker, build/run commands and tasks
  (also on the emulator and the board), and debugging through lldb-dap on
  the PC or a Mac, the klausscc emulator and the board's Linux. Plain
  JavaScript, no build step. Install: `editors/install-vscode.sh` (packages
  it and runs `code --install-extension`; on Linux or a Mac, and in a
  Remote-SSH window's terminal for the remote machine), then reload the
  window. See `vscode/README.md`.
- `vim/`: `syntax/kl.vim` and `ftdetect/kl.vim` (highlighting). Install:
  copy them into `~/.vim/syntax/` and `~/.vim/ftdetect/`, or point a plugin
  manager at the `vim/` folder. `vim/README.md` also shows how to use
  `klc lsp` from Neovim or vim-lsp.

Both colour the keywords, the built-in types (`i8`..`u64`, `uN`, `bool`,
`str`, `String`, `[dyn]`), literals (with `_`, `0x`, `0b`, `0o`, escapes),
`//`, `///` and nestable `/* */` comments, the built-in functions
(`print`, `alloc`, `free`, `append`, `panic`, `take`, `swap`, `clone`), the
ownership words (`box`, `unsafe`, and `raw` after `*` or `[]`), and the
hardware syntax:
`device`, `reg` with its access modes and attributes, bit fields,
`interrupt`, `shared`, `every`, `critical` and `wait until`; `extern`
and `export` before `fn` (C interop); `impl` before a type's name,
`self` and `Self` (methods); and `Option` and `Result` as types, their
variants `Some`, `None`, `Ok` and `Err`, `if let` and `while let`, and
`?` (VS Code colours `let` after `if` and `while` as part of the
condition; Vim keeps it a `let`). The contextual
words are coloured only where they are syntax, so they stay ordinary names
elsewhere.
