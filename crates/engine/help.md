# NoteBrace Help

NoteBrace is a fast editor for code and text. Everything it does is a command: in a menu, on a key,
or in the list of commands, **Tools > All Commands**. The keys on this page are the ones you have now.
**Help > List of Keys** shows all of them. They are few: whatever has none is in the menus and in the list of
commands, and **Settings > Keys** opens your own key file, where you can give it one.

## Going places

- **Go > Open by Name** opens a file by a part of its name. Add `:120` for a line, `@name` for a
  function or heading, `#word` for text. `view:40` goes to line 40 of the best match for "view".
- **Go > Symbol in This File** lists the functions, types and headings of the text in front, and
  **Go > Symbol in Project** those of all its files.
- **Go > Definition** goes to where the word at the caret is defined, **Go > Back** to where you were.
- Hold {Command|Ctrl} while you click a file in the side bar or an entry of a list, and it opens beside
  the text you have.

## Definitions and implementations

**Go > Definition** works in every language NoteBrace knows: it looks in its own list of the project's
symbols. With a language server it is exact, and **Go > Implementation** goes to the implementations of
an interface, a trait or a method. Both are also in the menu of a right click on a name.

NoteBrace brings no language servers. It uses those you have installed and your `PATH` leads to:
rust-analyzer, clangd, gopls, basedpyright, pyright or pylsp, typescript-language-server, sourcekit-lsp,
zls, lua-language-server, jdtls, kotlin-language-server, ruby-lsp or solargraph, intelephense or
phpactor, csharp-ls or omnisharp, bash-language-server, terraform-ls and a few more. In Settings, under
Git and Builds, you can name another one, or say where yours is.

A language server may run code of the project it reads, such as build scripts. So none starts because
you open a folder: it starts when you first ask for a definition or an implementation, and ends with the
window or the project. Large projects take it a while to read; the status bar says what is waited for,
and if you go on with something else, you stay there. Until then Definition goes by NoteBrace's own list
when the name is in it: ask once more later for the exact place. Files that hold secrets, such as `.env`,
are never sent to a language server. In Settings you can have servers start with the project, or never.

## Several carets

- **Select > Add Next Occurrence** selects the word at the caret, then the next one like it. Type to
  change them all.
- **Select > Skip to Next Occurrence** lets the last one go and takes the next.
- **Select > All Occurrences** selects every one.
- **Select > Caret on Each Line** puts a caret on each selected line.
- Hold {Command|Ctrl} and click to add a caret. Drag {with Option held|with Alt and Shift held, or with
  the middle button,} for a block of columns.
- **Select > Back to One Caret** ends it.

## Finding

- **Find > Find** and **Find > Replace** work in the text in front, **Find > Find in Files** in all files
  of the project.
- The results of Find in Files are a text: double-click a line to go to its place, or step from one to
  the next with **Find > Next Place Found**.
- `Look in` takes folders and patterns: `src, *.rs, -tests` looks in `src` at Rust files outside `tests`.
  `@project`, `@tabs` and `@this` stand for the project, the open texts and the text in front.
- Files above 512 MB, files that are not text and those that Settings > Project and Search names are not
  searched. The results say how many there were. Hidden folders, such as `node_modules`, are passed over.

## Files that are not text

A program, a picture or any other file that is not text opens as bytes, however large it is, and so does a
text above 512 MB. **View > Show as Bytes** shows a text this way too, and **View > Show as Text** goes
back. Nothing is written to such a file.

- The bar over the bytes chooses how they show: **Hex**, **Bits**, the readable **Text** in them, the
  **Picture** they are, or a **Map** of the whole file. A click in Text and Map goes to the place in Hex.
- Drag to select, {with Option held|with Alt and Shift held} for a rectangle, or hold Shift with the arrow
  keys. Two clicks take a block, three a row.
- The panel beside the bytes says what they mean as numbers, characters and dates. A click copies.
- Right-click to copy as text, as Base64, or as an array for C, Rust or Python.
- **Find > Find** finds bytes such as `de ad be ef`, and text. The `01` switch chooses between the two.
- **Go > Line** goes to an offset here: `1234`, `0x4D2`, or `+16` from the caret.
- Tab goes from the bytes to the controls around them, Escape goes back.

## Laying out code

**Edit > Beautify** lays out the selected lines, or the whole text when nothing is selected, and can be
undone in one step. Code is never laid out by itself.

- It knows HTML, CSS, SCSS, Less, JavaScript, TypeScript, XML, Python, C, C++, C#, Java, Q#, Rust and JSON.
- For C, C++, C# and Java it uses `clang-format`, and for Rust `rustfmt`, if you have them installed. Their
  settings files in your project count. Without them NoteBrace does it itself: it puts the lines and the
  spaces right, and does not move anything to another line.
- Tabs or spaces stay as they are in the file. The longest line is the first of `column_guides`, or 100.
- After it the code is compared with the code before. If it would say something else, or if there is a
  mistake in it, the text stays as it is and a message names the line.

## Building

**Build > Build** runs the build that fits the file or its project: `cargo`, `make`, `npm`, `go`, `python`
and others. **Build > Choose and Build** offers the choices. **Find > Next Place Found** steps through the
errors. Your own builds go into files that **Build > New Build File** starts.

## Making it yours

**Settings > Settings** shows every setting with its explanation. Search it in your own words: "make the
text bigger" finds the text size. **Settings > Settings as Text** shows the same settings as a file, beside
the defaults. Keys, snippets, themes and builds are files too: **Settings > Open Settings Folder** shows them.

**Settings > Key Scheme** gives you the keys you know from VS Code, Sublime Text or Vim; these names
belong to their owners, and NoteBrace is not connected with them.

Text you have not saved is kept when you quit, and is there again when you come back. Only when you
changed a file above 64 MB, NoteBrace asks before it quits.

## From the terminal

```sh
notebrace file.rs:120        # open a file at a line
notebrace .                  # open this folder
git diff | notebrace -       # open what a program prints
notebrace --wait notes.txt   # wait until the file is closed
```

If your shell does not know `notebrace`: https://github.com/eprojac/NoteBrace#install says where it is.
