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
