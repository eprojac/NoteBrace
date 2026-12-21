# notebrace-vim

Vim's modes, motions, operators and command line for the editor, without a window of its own.
`Vim::press` takes one key after the other and works on a `Host`: the editor around it, which holds the
text, the carets, the panes and the settings. The crate can so be tested with a plain text, and compared
with the real Vim.

## What it knows

The list in `src/help.rs` is everything this crate promises. The editor shows it in its key list, and
`docs/keys.md` has it under "Vim's own keys". It is meant to behave as Vim 9.1 does when started with
`vim -Nu NONE`, which reads no settings file.

What is not in the list means nothing here. Some keys that are not in it still do what they do in the real
one, because they come along with the code of keys that are in it, but nothing is promised about them, and
they may be gone tomorrow. Keys that are not in the list and not known go to the editor, which may use
them for its own commands.

Space, Backspace and Enter are not in the list as commands. In normal mode they move as in the real one:
right, left and down to the first character, going over line ends. They are the keys people type anyway.

## How it is tested

`tests/cases/*.jsonl` hold short cases, one in each line: a text, where the cursor is, the keys, sometimes
settings, and what the real Vim made of it: the text, the cursor, the mode, the registers, the marks of
the last change and how many steps undo has. `cargo test` compares this crate with those answers, so the
real Vim is not needed for it.

- `hand.jsonl` was written by hand: cases for each row of the list, and for what random keys found.
- `random.jsonl` was made by the test `make_cases`, from random keys.
- `cover.jsonl` holds cases for the parts that random keys seldom reach: items of patterns, the new
  text of `:s`, editing the command line, `%` on comments and `#if`, objects with counts, numbers for
  Ctrl-A, blocks over tabs and words of other scripts. `tests/cover_cases.py` writes it without the
  answers, which `answer_cases` then asks for.

`tests/editor.rs` tests what the real Vim cannot answer, as it is about the editor around: files, panes,
folds, settings, comments, the clipboard, marks in other texts, and the calls that the editor makes.

On a computer with Vim 9.1 three more tests ask the real one:

```text
cargo test -p notebrace-vim --test compare -- --ignored make_cases      # writes random.jsonl again
cargo test -p notebrace-vim --test compare -- --ignored answer_cases    # asks for every answer again
RUNS=20000 SEED=1 cargo test -p notebrace-vim --test compare -- --ignored random_keys
```

`random_keys` makes sequences of keys from the list, from the settings below and from a few texts, gives
them to both, and shows where they differ. It ran for more than 800,000 sequences; the last runs of
20,000 each showed nothing that is not in the list below.

The settings that the cases use are `ts` and `sw` (the width of a tab and of one step of indentation),
`et` (spaces instead of tabs) and `ai` (new lines get the indentation of the line before).

## What is different

These are the differences that are left, each with its reason. The comparison in `tests/compare.rs`
knows them, in the function `same`.

- **Keys that go into the text as names.** Where special keys end up in the text, as when a register
  that holds them is put in, the real one writes them in a way of its own, such as `<S-F12>`. The editor
  has other names for keys. Ctrl-R in insert mode with a register that holds keys of a recording types
  them there, so that Backspace deletes and Escape ends typing; here the characters go in as they are.
- **Ctrl-R in insert mode** types what the register holds there, so that `et` makes spaces of its tabs
  and `ai` indents its lines once more; here the text goes in as it is in the register.
- **Registers.** Only `"`, `0`, `a` to `z`, `A` to `Z`, `+` and `_` are here, as the list says. The real
  one also has `1` to `9`, `-`, `.`, `:`, `%`, `/`, `#`, `*` and `=`.
- **Ctrl-W after the keys of a pane.** Only `h j k l w s v c` are here. The real one has more, such as
  Ctrl-W Tab. Moving to another pane or closing the last one is the editor's work.
- **Ctrl-T while text is selected** belongs to the editor, which indents the lines with it.
- **A text without any character.** The real one tells a text without lines from a text with one empty
  line; the editor has only the second one. So after all lines were deleted, a line break matched with
  `\n` in the last line is found there and not here, and indentation made with Ctrl-T or Ctrl-D in it
  stays there.
- **A command that changes nothing** is a step that undo takes back there, and none here. So is
  Ctrl-A or Ctrl-X where the line has no number.
- **`:s` with `c`.** There what was replaced in each line is a step of its own for undo; here the whole
  command is one.
- **`\n` in the new text of `:s`** makes a line break here, as `\r` does; there it puts in a NUL
  character, which the real one shows as `^@`.
- **`.` after an operator on a selection that went to the end of the line with `$`.** There the
  repeated selection begins at the start of the line, here at the cursor, and its last column is worked
  out in another way.
- **`A` on a selection of characters or lines.** There the place where typing begins depends on a
  selection made before; here it is behind the last selected character.
- **Backspace in replace mode** after a command that replaced characters in another way, such as `r`:
  the real one brings back characters that it did not replace in this insertion.
- **Up and down in an insertion with a count**, such as `3i`, also in a command after Ctrl-O: the real one
  goes to a column it kept from before the insertion, or to the one of the cursor on the last typed
  character.
- **`gv` right after an operator that ended with `f`, `t`, `F` or `T`**, and **`r` followed by `O`**
  while text is selected: the real one looks up the key after `r` while the selection is still there.
- **`r` followed by Enter while characters or lines are selected:** there each selected character becomes
  the character of Enter itself, `^M`; here a line break, as in a block.
- **Typing in a block** with `I`, `A`, `c` or `C`, where the cursor was moved (also after Ctrl-O) or the
  line indented with Ctrl-T or Ctrl-D before typing, in lines with tabs or wide characters or with typed
  letters of more than one byte, after `$` or `C`, or where Backspace, Ctrl-W or Ctrl-U deleted more than
  was typed: the real one mixes up the columns of tabs and wide characters with bytes there, and takes
  deleted text as typed.
- **Up and down right after undo of a tab typed in the last line:** the real one aims for the column where
  the tab ended.
- **Up and down after a bracket or quote object while selecting, on a tab:** the real one goes to a column that it
  worked out while it looked for the brackets or quotes.
- **Up and down on a tab after Ctrl-A or Ctrl-X while selecting**, after a motion with a count that could not
  go: the real one aims for the column where the tab begins.
- **A jump back after undo of `:s` that made line breaks in several lines:** the real one undoes each line on its
  own and moves a jump that stood in such a line to the first line of it; here the undo is one change.
- **`y` with Ctrl-V over no column**, as in `y` Ctrl-V `#` where the search comes back to the cursor:
  the real one marks the end of the change in the line before.
- **Enter in replace mode inside the indentation** with `ai`: the real one keeps the blanks behind
  the cursor.
- **An empty pattern** in a search right after `:s` used the pattern of the search before `:s` there.
- **A jump from a line that was joined to the one above while typing:** the real one forgets the jump.
- **Letters with combining marks in patterns:** there `[a]` takes the `a` of `à` and leaves its mark,
  and `a.` finds nothing in `à`; here `[a]` takes the mark with it, and `.` takes the mark behind `a`.
- **Words in patterns, `*` and `#` between letters of scripts such as Chinese and Latin ones:** there
  a word begins where the script changes; here only where letters meet signs or blanks.
- **Undo of several commands that one register played:** the real one puts the cursor in the first line
  that the first of them changed.
- **Marks of the change while an insertion goes on**, and the width of a block that reaches to the end
  of every line, as a register keeps it, may be worked out in other ways; the text is the same.
- **`` `] `` after a change that ended on a letter with a combining mark:** there the mark is on the last
  byte of the combining mark, so that `` y`] `` takes the letter without it; here the mark is on the
  letter, and such a motion takes nothing. So also an operator with `T` back to such a letter takes its
  combining marks there and leaves them here.
- **`p` while `gv` selected a place behind the end of a line of wide characters** that got shorter:
  there it deletes nothing, and the registers and marks stay as they were.
- **`%` inside quotes in lines that go on in the next one with a backslash:** the real one counts the
  quotes of such lines in a way of its own.
- **`:` while an operator waits**, as in `d:`: the real one takes the command line as a motion.
- **`=` and `gc`** ask the editor, which indents and makes comments as the language of the text asks.
  `=` in the real one indents as for C. Its comment package comments only from the column of a motion that
  stays in one line, and `gcgc` means nothing there.

- **Some items of patterns** are not here: `\i`, `\k`, `\f`, `\p` and their capitals, `\%[]`, `\%^`,
  `\%$`, `\%V`, `\%23l`, `\%23c`, `\%23v`, `\%d123`, `\%x2a`, `\%u20ac` (also in `[]`), `\_^`, `\_$`,
  and `\@<=` or `\@<!` after a part that can have more than one length. A search with them says here
  that it does not know them.
- **`:s` with `\=`**, which calculates the new text, and **`|`** between two commands are not here.

- **Search offsets**, as in `/word/e`, are not in the list: here such a search only says that it does
  not know them. Other text after the second `/` means nothing, as there.
