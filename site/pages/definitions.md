---
title: Definitions
description: Go to where a name is defined, implemented and used, with NoteBrace's own index of the project or with a language server.
---
## Without a language server

{{Go > Definition}} works in every language NoteBrace knows: it looks in its own list of the project's symbols. Rest the
pointer on a name to see where it is defined ({{setting:hover_shows_definitions}}). Go to Definition and Where It Is Used
are also in the menu of a right click on a name, and so is Go to Implementation when a language server can answer it.

![The menu of a right click on a name: Go to Definition and Where It Is Used.](shot:definition)

## With a language server

With a language server the place is exact, and {{Go > Implementation}} goes to the implementations of an interface, a
trait or a method.

NoteBrace brings no language servers. It uses those you have installed and your `PATH` leads to: rust-analyzer,
clangd, gopls, basedpyright, pyright or pylsp, typescript-language-server, sourcekit-lsp, zls, lua-language-server,
jdtls, kotlin-language-server, ruby-lsp or solargraph, intelephense or phpactor, csharp-ls or omnisharp,
bash-language-server, terraform-ls and a few more. In the settings, under [Git and Builds](settings/code.html), you
can name another one, or say where yours is: {{setting:language_server_commands}}.

## When a server starts

A language server may run code of the project it reads, such as build scripts. So none starts because you open a
folder: it starts when you first ask for a definition or an implementation, and ends with the window or the project.

- Large projects take it a while to read; the status bar says what is waited for, and if you go on with something
  else, you stay there.
- Until then, Definition goes by NoteBrace's own list when the name is in it: ask once more later for the exact place.
- Files that hold secrets, such as `.env`, are never sent to a language server.

{{setting:language_servers}} can start servers with the project instead, or never.
