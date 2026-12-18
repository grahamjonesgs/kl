# Kl for Vim

`syntax/kl.vim` highlights Kl; `ftdetect/kl.vim` sets the filetype for
`*.kl` (it overrides Vim's built-in guess of "karel" for that extension).

Install by copying into your Vim runtime:

```
mkdir -p ~/.vim/syntax ~/.vim/ftdetect
cp syntax/kl.vim ~/.vim/syntax/
cp ftdetect/kl.vim ~/.vim/ftdetect/
```

or with a plugin manager that takes a local directory, for example
vim-plug: `Plug '~/Documents/src/kl/editors/vim'`. Neovim: use
`~/.config/nvim/` in place of `~/.vim/`.

## Language server

Vim itself only highlights. With an LSP client, `klc lsp` (stdio) gives
diagnostics, hover, go to definition, references, completion, document
symbols, rename, signature help, quick fixes (code actions) and formatting
(`klc fmt`: `vim.lsp.buf.format()` in Neovim,
`:LspDocumentFormat` in vim-lsp). Without one, `:w | !klc fmt %` then `:e`
formats the file; don't filter the buffer with `:%!klc fmt --stdin`, which
writes nothing on a syntax error. The target (`x86_64-linux`, `klausscpu-linux` or `klausscpu-none`)
goes in the initialization options. Not tested; adjust the klc path: the
Kl klc that `bootstrap/build.sh` installs is `<kl>/build/klc` (with
`klc-tools` beside it, which `klc lsp` runs); the Rust klc,
`target/release/klc`, works the same until h2 retires it.

Neovim (0.8 or later), in `~/.config/nvim/init.lua`:

```lua
vim.api.nvim_create_autocmd('FileType', {
  pattern = 'kl',
  callback = function(args)
    vim.lsp.start({
      name = 'klc',
      cmd = { vim.fn.expand('~/Documents/src/kl/build/klc'), 'lsp' },
      root_dir = vim.fs.dirname(args.file),
      init_options = { target = 'x86_64-linux' },
    })
  end,
})
```

Vim with [vim-lsp](https://github.com/prabirshrestha/vim-lsp), in `~/.vimrc`:

```vim
if executable('klc')
  au User lsp_setup call lsp#register_server({
    \ 'name': 'klc',
    \ 'cmd': {server_info->['klc', 'lsp']},
    \ 'allowlist': ['kl'],
    \ 'initialization_options': {'target': 'x86_64-linux'},
    \ })
endif
```
