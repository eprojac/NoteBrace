---
title: Key schemes
description: NoteBrace's own keys, or the keys you know from VS Code, Sublime Text or Vim. Your own keys come on top of any of them.
---
NoteBrace comes with four key schemes: its own, which you have unless you choose another, and the keys you know from
VS Code, Sublime Text or Vim. Choose one in {{Settings > Key Scheme}}. The names of these editors belong to their
owners, and NoteBrace is not connected with them.

![The page Keys of the settings: the four schemes, each with a few of its keys.](shot:settings-keys)

## Few keys, on purpose

Each scheme has one key for each thing to learn, 50 to 100 of them. Whatever else NoteBrace can do is in the menus and
in the list of all commands, and your own key file can give it a key: {{Settings > Keys}}. [Keys of every
scheme](reference/keys.html) shows them all.

An empty place means that the scheme has no key for it, mostly because that editor has none or cannot do it. The other
way round, a scheme has NoteBrace's own key for a few things that its editor has no key for.

## When the system has the key

- A Mac laptop needs Fn for the F keys.
- On a Mac, four keys of the VS Code scheme, `⌥Z`, `⌥⇧A`, `⌥⇧F` and `⌥⇧I`, type a sign on some keyboards.
- A Mac shows all windows with `⌃⇧↑` and `⌃⇧↓`, which the Sublime Text scheme has for carets above and below. System
  Settings > Keyboard > Keyboard Shortcuts > Mission Control switches that off.
- On Linux, GNOME keeps `Ctrl+Alt+Shift+Down` and `Alt+F5` of the VS Code scheme, and KDE `Ctrl+F2` and `Alt+F3` of
  the Sublime Text scheme.
- Where `[` and `]` need AltGr or Option, as on a German keyboard, `Tab` and `Shift+Tab` indent selected lines too.
- Where one types Chinese, `Ctrl+Space` may belong to the input method.

## Your own keys

{{Settings > Keys}} opens your key file, `User/keys-mac.json` or `User/keys-windows-linux.json` in the
[settings folder](settings/index.html#folder), beside the keys of your scheme. A key there is written
`{"keys": "super+alt+l", "run": "go.line", "with": {"line": 1}}`: `run` is the command and `with` its arguments.
`platform` and `when` say where it counts, and an empty `run` takes a key away.
