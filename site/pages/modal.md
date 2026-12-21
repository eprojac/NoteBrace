---
title: Vim mode
description: The modes, motions, operators, text objects, registers, macros and command line of Vim, compared with Vim 9.1 in more than 5,000 cases.
---
With the key scheme Vim ({{Settings > Key Scheme}}), NoteBrace has Vim's modes, motions, operators, text objects,
registers, macros and command line. They do what Vim's version 9.1 does in more than 5,000 compared cases. The name
Vim belongs to its owners, and NoteBrace is not connected with them.

![Vim mode in the normal mode, with a substitution typed on the command line at the bottom.](shot:modal)

The keys of Vim itself need no Command key on a Mac. On Windows and Linux Vim has most letters with Ctrl, so the app
wants Shift with them. [Keys of every scheme](reference/keys.html) lists them under the scheme Vim.

## Settings for Vim

- {{setting:vim_ctrl_keys}}: Ctrl+V selects a block and Ctrl+D scrolls. Off: Ctrl+C copies and Ctrl+V pastes.
- {{setting:vim_clipboard}}: what is yanked or deleted can be pasted in other programs.
- {{setting:vim_leave_insert}}: letters such as `jk` that leave insert mode when typed one after the other.

## A leader key, and other keyboards

Your key file can give it a leader key: `{"keys": "space w", "run": "file.save", "when": [{"ask": "vim_mode", "is": "normal"}]}`
saves with Space and then W in normal mode. With a keyboard that has no Latin letters, the keys outside insert mode count
by their place on a US keyboard, except where a character is asked for, as after `f` or `r`.
