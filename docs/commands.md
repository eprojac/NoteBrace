# Commands and keys

Every command with its id and its default keys. Command, the ⌘ key of a Mac, is written `super`, and Option
`alt`. Two keys with a space between them are pressed one after the other: `super+k super+d`. `Windows` or
`Linux` before a key means that only this system has it. A remark in brackets says when the key works.

These are NoteBrace's own keys, which you have unless you choose another scheme in Settings > Key Scheme;
[keys.md](keys.md) shows all schemes side by side. They are few, so that a person can know them. Every other
command is in the menus and in the list of commands (`super+shift+p`), and you can give it a key in your own
key file.

A command runs from a key (Settings > Keys), from a macro, or from a terminal:
`notebrace --command text.upper`, and with arguments `notebrace --command go.line '{"line": 120}'`. Where a
command takes arguments and the table lists none, it asks or uses the caret's place.

The key files in `crates/config/data/keys/` hold the same keys, and `crates/config/tests/docs.rs` compares
the two and the commands registered in `crates/engine/src/cmd/`. Change all three together.

| Command | Arguments | macOS | Windows and Linux |
|---|---|---|---|
| file.new | | super+n | ctrl+n |
| file.open | | super+o | ctrl+o |
| file.openFolder {"path","add"}, file.openRecent, file.clearRecent | | | |
| file.reopenClosed | | super+shift+t | ctrl+shift+t |
| file.save | | super+s | ctrl+s |
| file.saveAs | | super+shift+s | ctrl+shift+s |
| file.saveAll, file.revert, file.keepMine, file.reopenWithEncoding {"encoding"} | | | |
| file.close | | super+w | ctrl+w |
| file.switchHeader, file.copyPath, file.reveal, file.rename {"path","to"}, file.duplicate {"path"}, file.create {"path"}, file.createFolder {"path"}, file.trash {"path","confirmed"} | | | |
| window.new | | super+shift+n | ctrl+shift+n |
| window.close | | | |
| edit.undo | | super+z | ctrl+z |
| edit.redo | | super+shift+z | Windows ctrl+y; Linux ctrl+shift+z |
| edit.redo | {"orRepeat":true} | | |
| select.earlier | | super+u | ctrl+u |
| select.later | | | |
| edit.cut | | super+x | ctrl+x, shift+delete |
| edit.copy | | super+c | ctrl+c |
| edit.paste | | super+v | ctrl+v |
| edit.pasteAndIndent | | super+shift+v | ctrl+shift+v |
| edit.setClipboard | {"text":"…"} | | |
| edit.pasteFromHistory | | | |
| edit.newline | | enter, shift+enter | enter, shift+enter |
| edit.tab | | tab | tab |
| edit.untab | | shift+tab | shift+tab |
| edit.delete | {"by":"characters","forward":false} | backspace, shift+backspace, ctrl+h | backspace, shift+backspace |
| edit.delete | {"by":"characters","forward":true} | delete, ctrl+d | delete |
| edit.delete | {"by":"words","forward":false} | alt+backspace | ctrl+backspace |
| edit.delete | {"by":"words","forward":true} | alt+delete | ctrl+delete |
| edit.delete | {"by":"subwords","forward":false} | | |
| edit.delete | {"by":"subwords","forward":true} | | |
| edit.delete | {"by":"line","forward":false} | super+backspace | ctrl+shift+backspace |
| edit.delete | {"by":"line","forward":true} | super+delete, ctrl+k | ctrl+shift+delete |
| edit.putBack | | ctrl+y | |
| edit.swapNeighbours | | ctrl+t | |
| edit.setMark, edit.selectToMark, edit.deleteToMark, edit.swapWithMark, edit.clearMark | | | |
| caret.move | {"by":"characters","forward":false} | left, ctrl+b | left |
| caret.move | {"by":"characters","forward":true} | right, ctrl+f | right |
| caret.move | {"by":"lines","forward":false} | up, ctrl+p | up |
| caret.move | {"by":"lines","forward":true} | down, ctrl+n | down |
| caret.move | {"by":"words","forward":false} | alt+left | ctrl+left |
| caret.move | {"by":"words","forward":true} | alt+right | ctrl+right |
| caret.move | {"by":"subwords","forward":false} | | |
| caret.move | {"by":"subwords","forward":true} | | |
| caret.move | {"by":"pages","forward":false} | pageup | pageup |
| caret.move | {"by":"pages","forward":true} | pagedown | pagedown |
| caret.moveTo | {"to":"lineStart"} | super+left, home | home |
| caret.moveTo | {"to":"lineEnd"} | super+right, end | end |
| caret.moveTo | {"to":"hardLineStart"} | ctrl+a | |
| caret.moveTo | {"to":"hardLineEnd"} | ctrl+e | |
| caret.moveTo | {"to":"fileStart"} | super+up | ctrl+home |
| caret.moveTo | {"to":"fileEnd"} | super+down | ctrl+end |
| caret.moveTo | {"to":"bracket"} | ctrl+m | ctrl+m |
| (each caret.move and caret.moveTo above, except bracket and ctrl with a letter, also with shift held) | + "extend":true | shift+… | shift+… |
| caret.set | {"line":1,"column":1} or {"offset":0,"anchor":0} | | |
| select.all | | super+a | ctrl+a |
| select.line | | super+l | ctrl+l |
| select.addNext | | super+d | ctrl+d |
| select.skipNext | | super+k | ctrl+k |
| select.allMatches | | super+shift+l | ctrl+shift+l |
| select.splitIntoLines | | super+alt+s | alt+shift+s |
| select.addLine | {"forward":false} | super+alt+up | alt+shift+up |
| select.addLine | {"forward":true} | super+alt+down | alt+shift+down |
| select.single | | escape | escape |
| select.scope, select.brackets | | | |
| select.expand | | super+shift+e | ctrl+shift+e |
| select.tag | | super+shift+e (when language: text with tags) | ctrl+shift+e (when language) |
| select.word, select.indentation, select.paragraph, select.invert | | | |
| lines.indent | | super+] | ctrl+] |
| lines.unindent | | super+[ | ctrl+[ |
| lines.moveUp | | alt+up | alt+up |
| lines.moveDown | | alt+down | alt+down |
| lines.duplicate | | super+shift+d | ctrl+shift+d |
| lines.delete | | super+shift+k | ctrl+shift+k |
| lines.join | | super+shift+j | ctrl+shift+j |
| lines.insertAfter | | super+enter | ctrl+enter |
| lines.insertBefore | | super+shift+enter | ctrl+shift+enter |
| lines.comment | | super+/ | ctrl+/ |
| lines.blockComment | | super+alt+/ | ctrl+shift+/ |
| lines.reindent, lines.reverse, lines.unique, lines.sortNumeric, lines.trimTrailing, lines.shuffle, lines.sort | | | |
| lines.sort | {"caseSensitive":true} | | |
| lines.wrap | | | |
| text.upper | | super+alt+shift+u | alt+shift+u |
| text.lower | | super+alt+u | alt+u |
| text.title, text.snake, text.camel, text.kebab, text.pascal, text.swapCase, text.upperSnake, text.tabsToSpaces, text.spacesToTabs, text.encodeBase64, text.decodeBase64, text.encodeUrl, text.decodeUrl, text.encodeHtml, text.decodeHtml, text.insertDate | | | |
| text.beautify (the selected lines, else the whole text) | | super+alt+j | alt+shift+j |
| text.minify, text.closeTag, text.wrapWithTag | | | |
| find.show | {"panel":"find"} | super+f | ctrl+f |
| find.show | {"panel":"replace"} | super+alt+f | ctrl+h |
| find.show | {"panel":"files"} | super+shift+f | ctrl+shift+f |
| find.show | {"panel":"live"} | | |
| find.show | {"panel":"live","backwards":true} | | |
| find.next | | super+g | f3 |
| find.next {"stay"} | | | |
| find.previous | | super+shift+g | shift+f3 |
| find.useSelection | | super+e | ctrl+e |
| find.useSelectionForReplace | | | |
| find.sameWord | {"forward":true} | | |
| find.sameWord | {"forward":false} | | |
| find.selectAll | | alt+enter (while the find panel has the keyboard) | alt+enter (while the find panel has the keyboard) |
| find.replaceNext | | | |
| find.replaceAll | | super+alt+enter (while the replace panel is open) | ctrl+alt+enter (while the replace panel is open) |
| find.replaceInFiles | | super+alt+enter (while the panel for files is open) | ctrl+alt+enter (while the panel for files is open) |
| find.toggle | {"option":"regex"} | super+alt+r (while a find panel is open) | alt+r (while a find panel is open) |
| find.toggle | {"option":"case"} | super+alt+c (while a find panel is open) | alt+c (while a find panel is open) |
| find.toggle | {"option":"word"} | super+alt+w (while a find panel is open) | alt+w (while a find panel is open) |
| find.toggle | {"option":"preserveCase"}, also "selection", "wrap", "highlight", "context" and "bytes" | | |
| find.set | {"pattern","replacement","where","regex","case","word","preserveCase","wrap","highlight","context","bytes","go"} | | |
| find.inFiles, find.cancel | | | |
| find.openResult | | enter (when language: the results of Find in Files) | enter (when language) |
| go.byName | | super+p | ctrl+p |
| go.symbol | | super+shift+o | ctrl+shift+o |
| go.symbolInProject | | super+t | ctrl+t |
| go.line | | ctrl+g | ctrl+g |
| go.offset {"offset":"1234, 0x4D2, +16 or -16"}, go.text | | | |
| go.definition | | f12 | f12 |
| go.definition | {"beside":true} | | |
| go.implementation | | super+f12 | ctrl+f12 |
| go.implementation | {"beside":true} | | |
| go.uses | | shift+f12 | shift+f12 |
| go.uses | {"beside":true} | | |
| go.back | | ctrl+- | alt+left |
| go.forward | | ctrl+shift+- | alt+right |
| go.nextFound | | f4 | f4 |
| go.previousFound | | shift+f4 | shift+f4 |
| go.nextChange | | f7 | f7 |
| go.previousChange | | shift+f7 | shift+f7 |
| go.place {"path","line","column"}, go.problemAt {"line"}, go.centre, go.nextMisspelling, go.previousMisspelling | | | |
| bookmark.toggle | | super+shift+m | ctrl+shift+m |
| bookmark.next | | f2 | f2 |
| bookmark.previous | | shift+f2 | shift+f2 |
| bookmark.clear, bookmark.selectAll | | | |
| diff.toggleHunk, diff.revertHunk, diff.showUnsaved | | | |
| tab.next | | super+shift+] | ctrl+pagedown |
| tab.previous | | super+shift+[ | ctrl+pageup |
| tab.recent | {"forward":true} | ctrl+tab | ctrl+tab |
| tab.recent | {"forward":false} | ctrl+shift+tab | ctrl+shift+tab |
| tab.select | {"index":0} … {"index":8} | super+1 … super+9 | alt+1 … alt+9 |
| tab.closeOthers, tab.closeToRight, tab.closeUnmodified, tab.closeAll | | | |
| tab.secondView | | super+\ | ctrl+\ |
| tab.closeDeleted, tab.duplicate, tab.activate {"view"}, tab.keep {"view"}, tab.toggleShown {"view"}, tab.move {"view","group","index"}, tab.toNewWindow {"view"} | | | |
| pane.focus | {"index":0} … {"index":8} | | |
| pane.moveTab | {"index":0} | | |
| pane.new | {"moveTab":true} | | |
| pane.new, pane.close | | | |
| pane.focusNext | {"forward":true} | f6 | f6 |
| pane.focusNext | {"forward":false} | shift+f6 | shift+f6 |
| pane.moveTabNext | {"forward":true} | | |
| pane.moveTabNext | {"forward":false} | | |
| view.panes | {"panes":"one"}, also "two-beside", "two-stacked", "three-beside", "three-stacked", "four-beside" and "two-by-two" | | |
| view.sideBar | | super+b | ctrl+b |
| view.focusSideBar | | super+0 | ctrl+0 |
| view.revealInSideBar, view.minimap | | | |
| view.wrap | | super+alt+z | alt+z |
| view.lineNumbers, view.blanks, view.tabs, view.statusBar, view.menuBar, view.indentGuides, view.guides {"columns"} | | | |
| view.hideSecrets {"on"} | | super+shift+h | ctrl+shift+h |
| view.longValues, view.overwrite, view.spellCheck | | | |
| view.fullScreen | | ctrl+super+f | f11 |
| view.focusMode | | | |
| view.panel | | ctrl+` | ctrl+` |
| view.panel | {"panel":"output"}, also "find", "replace" and "files" | | |
| view.closePanel | | escape (while a panel is open) | escape (while a panel is open) |
| view.scrollLines | {"amount":1} / {"amount":-1} | | |
| view.fontLarger | | super+=, super++ | ctrl+=, ctrl++ |
| view.fontSmaller | | super+- | ctrl+- |
| view.fontReset, view.asBytes, view.asText | | | |
| bytes.show {"as":"hex, bits, text, picture or map"}, bytes.copy {"as":"hex, text, c, rust, python or base64"}, bytes.row {"bytes":"0, 8, 16 or 32"}, bytes.block {"size":"1, 2, 4 or 8"}, bytes.order {"little"} | | | |
| view.language {"language"}, view.theme {"id"}, view.languageForEnding {"extension","language"}, view.encoding, view.lineEnding {"to"}, view.indentation {"tabs","width","convert"} | | | |
| fold.fold | | super+alt+[ | ctrl+shift+[ |
| fold.unfold | | super+alt+] | ctrl+shift+] |
| fold.unfoldAll | | super+alt+shift+] | alt+shift+] |
| fold.all | | super+alt+shift+[ | alt+shift+[ |
| fold.level | {"level":2} … {"level":9} | | |
| fold.toggleLine | {"line":0} | | |
| tools.commands | | super+shift+p | ctrl+shift+p |
| tools.suggest | | ctrl+space, alt+escape | ctrl+space, ctrl+i |
| tools.build | | super+shift+b | ctrl+shift+b |
| tools.pickBuild | | | |
| tools.stopBuild | | ctrl+c | ctrl+break |
| tools.saveMacro, tools.expandAbbreviation, tools.chooseBuild {"name"}, tools.snippets, tools.newSnippet, tools.newBuild, tools.countWords | | | |
| tools.recordMacro | | f8 | f8 |
| tools.playMacro | | shift+f8 | shift+f8 |
| tools.showScope | | | |
| project.switch, project.open, project.save, project.close, project.edit, project.addFolder, project.removeFolder {"path"}, project.removeFolders, project.refresh | | | |
| settings.open {"page","find"} | | super+, | ctrl+, |
| settings.text, settings.keys, settings.language, settings.palette, settings.folder, settings.reload | | | |
| settings.keyScheme {"scheme":"notebrace, vscode, sublime or vim"} | | | |
| settings.set | {"name":"text_size","value":14,"window":true} | | |
| settings.switch {"name"}, settings.reset {"name"} | | | |
| spelling.add {"word","window"} | | | |
| app.help | | | f1 |
| app.keyList | | super+shift+, | ctrl+shift+, |
| app.about | | | |
| app.quit | | super+q | Linux ctrl+q |
| suggestion.accept | | tab, enter (while the completion list is open) | tab, enter (while the completion list is open) |
| suggestion.next | | down, ctrl+n (while the completion list is open) | down (while the completion list is open) |
| suggestion.previous | | up, ctrl+p (while the completion list is open) | up (while the completion list is open) |
| suggestion.next | {"page":true} | pagedown (while the completion list is open) | pagedown (while the completion list is open) |
| suggestion.previous | {"page":true} | pageup (while the completion list is open) | pageup (while the completion list is open) |
| suggestion.cancel | | escape (while the completion list is open) | escape (while the completion list is open) |
| snippet.nextField | | tab (when snippet_has_next) | tab (when snippet_has_next) |
| snippet.previousField | | shift+tab (when snippet_has_previous) | shift+tab (when snippet_has_previous) |
| snippet.expand | | tab (when snippet_before_caret) | tab (when snippet_before_caret) |
| snippet.leave | | escape (when snippet_has_next) | escape (when snippet_has_next) |
| text.insertPair | {"open":"(","close":")"} | the opening character, by context (see below) | same |
| text.stepOver | {"character":")"} | the closing character when it is next | same |
| text.deletePair | | backspace between an empty pair | same |
| text.openBraces | | enter between `{` and `}` (also `[ ]`, `( )`, `<tag>` and `</tag>`) | same |
| macro | {"commands":[["id",{args}],…]} or {"name":"a saved macro"} | for the user's own bindings | |
| text.replaceRange | {"start":0,"end":3,"text":"…"} | | |
| text.insert | {"characters":"x"} | plain typing, sent by the front end, never bound | |
| text.insertSnippet | {"contents":"($0)"} or {"name":"trigger"} | | |

## Bindings that depend on where the caret is

Written with conditions, which are in `crates/config`.

- Typing `( [ { " ' \`` inserts the pair when nothing is selected and the next character is a space,
  closing bracket or line end; with a selection it wraps the selection. Quotes do not pair inside
  a string or after a word character. Typing the closing character when it is next steps over it.
  Backspace between an empty pair removes both. Enter between `{` and `}`, or between
  a tag and its closing tag, opens an indented line.
- `tab` goes: accept completion (in a snippet field only one that is meant, as for `enter`), next
  snippet field, expand a snippet trigger or abbreviation, else indent. `shift+tab`: previous snippet field, else unindent.
- `enter` goes: accept a completion that is meant (picked with the arrow keys, asked for, or one that
  goes on from the two or more letters typed when those are not a word yet), open the result at the caret in the results of Find in Files, open
  a pair of brackets, else a new line.
- `escape` goes: close the panel when the keyboard is in it, close the completion list, leave the
  snippet, back to one caret from several, close the panel, drop the selection, else hide the errors of the last build.
- `super+shift+e` on a Mac and `ctrl+shift+e` elsewhere grow the selection to the next larger thing. Where
  the text has tags (HTML, XML, Vue and Svelte outside their scripts and styles) they go by elements.
- Questions the editor answers: `setting.<name>`, `nothing_selected` (bool), `carets`,
  `before_caret`, `after_caret` (the line before and after each caret, to be
  held against a pattern), `selected_text`, `scope` (the scope at the caret; its parents fit too),
  `language` (key), `suggestions_open`, `suggestion_is_meant`, `snippet_has_next`, `snippet_has_previous`, `snippet_before_caret`
  (text before the caret is a trigger), `panel_open`, `panel` (find, replace, files, live,
  output), `panel_focused`, `popup_open`, `palette_open`, `scope_at_line_end`,
  `recording_macro`, `last_command`, `read_only`, `side_bar_open`, `group_has_several`, `vim_mode`
  (normal, insert, replace, visual, visual_line, visual_block, command; empty with other key schemes).

## With the keys of Vim

- A key press goes to the user's own key file first, then to Vim, then to the bindings of the scheme. A
  command that is begun, such as `d`, and the line for `:` and `/` get their keys before all of these.
  `{"keys": "space w", "run": "file.save", "when": [{"ask": "vim_mode", "is": "normal"}]}` makes the
  space bar a leader. Where the next key leads nowhere, the keys go to Vim as they were pressed: with
  `j j` bound in insert mode, `j` and `x` type `jx`.
- Command keys on a Mac are never Vim's. With `vim_ctrl_keys` off neither are keys with Ctrl. What the
  scheme has on Ctrl+Shift with a letter then needs no Shift: `ctrl+c` copies.
- Insert mode types as with the other schemes: suggestions, closing brackets, snippets, several carets,
  and what is selected with Shift gives way to what is typed. Escape closes the suggestions and leaves
  insert mode at once. In normal mode, with nothing begun, it closes the panel.
- With a keyboard that has no Latin letters, a key outside insert mode counts by its place on a US
  keyboard, but not where a character of the text is asked for, as after `f` or `r`.
- The windows of Vim are the texts that show: `ctrl+w w` goes round them, `:q` closes the one in front.
- What is yanked and deleted stays out of the clipboard of the system unless `vim_clipboard` is on.
- Vim rests where a file shows as bytes. In the results of Find in Files Enter opens the place.
- Only the keys and commands of Vim that people use most are there. Everything else has no key, is in the
  menus and in the list of commands, and can get a key in the user's own key file.

## Where bytes show

A tab that shows the bytes of a file has the same keys. `caret.move`, `caret.moveTo`, `caret.set`,
`select.all`, `edit.copy`, `find.next`, `find.previous`, `find.useSelection`, `go.centre` and
`view.scrollLines` work on bytes there, `go.line` is `go.offset`, `select.single` (`escape`) also stops a
search, and `edit.newline` (`enter`) goes from the Text and Map views to the place in Hex. All other
commands about text say that they need the file as text.

## Keys the system takes

- A Mac uses these itself unless they are switched off in System Settings > Keyboard > Keyboard
  Shortcuts: `ctrl` with an arrow key (all windows, change space), `super+space` (Spotlight), `ctrl+space` with
  several keyboard layouts (input source; `alt+escape` suggests too), `f11` (the desktop), and `ctrl+f1` to
  `ctrl+f8` (move the keyboard to the menu bar, the Dock or a toolbar).
- Windows closes the window with `alt+f4`, so no file of keys has it.
- Linux desktops take `alt` and `ctrl+alt` with the arrow keys and many F keys: GNOME `alt+f2`, `alt+f5` to
  `alt+f8` and `alt+f10`, KDE `alt+f3`, `ctrl+f1` to `ctrl+f4`, `ctrl+f7`, `ctrl+f9` and `ctrl+f10`. IBus, the
  input method, takes `ctrl+shift+u` (type a character by its number).
- Input methods for Chinese take `ctrl+space` on Windows and Linux; `ctrl+i` suggests too.
- None of these is a key of NoteBrace's own, except where there is a second one. [keys.md](keys.md) names those
  in other schemes.
- No default key is Option with a letter or sign alone on a Mac, or `ctrl+alt` with a letter on Windows:
  these type characters on common keyboard layouts. [keys.md](keys.md) names the four exceptions, which are
  in another scheme.

## No two keys in each other's way

When several bindings fit a key press, the last one in the file runs. Two bindings with the same keys
are therefore written with the more particular one later: either its conditions include those of the
earlier one, or the order is one of the chains above (`tab`, `enter`, `escape`).
`crates/config/tests/keys.rs` goes through every case and fails on anything else.

# Settings

Every setting with its default, under the name it has in the settings file. Settings > Settings as Text explains
each one.

| Group | Settings |
|---|---|
| Look | theme "auto" (follows the system; or a name), theme_dark "Clay Dark", theme_light "Clay Light", text_font "" (empty: the bundled font), text_size 13.0, space_above_lines 1.0, space_below_lines 1.0, ligatures false, interface_scale 1.0, caret_motion "fade" (fade, blink, pulse, steady), caret_thick false, caret_block false, tint_caret_line true, strong_caret_number true, line_numbers true, count_from_caret false, show_gutter true, text_margin 6.0, fold_arrows true, fold_arrows_on_hover true, column_guides [], visible_blanks "selected" (never, selected, always), indent_lines ["every","current"] (every, current), minimap_outline false, minimap true, minimap_width 100, scroll_beyond_end true, wheel_speed 1.0, shorten_long_values true, shorten_from 127, hide_secrets false (stars for passwords, keys and tokens, and for every value in `.env` files; a project cannot switch it off), mark_brackets true, mark_tags true, mark_same_text true, smooth_motion true, dim_other_groups true |
| Text | indent_width 4, indent_with_spaces false, indent_from_file true, indent_new_lines true, indent_after_brackets true, clear_unused_indent true, wrap_lines true (true, false, "auto": only in prose), wrap_column 0, wrap_keeps_indent true, word_breaks "()[]{}<>\"'`.,:;!?/\\\|&@#$%^~*+-=", close_brackets true, close_tags true, drag_selection true, copy_whole_line true, shift_tab_outdents true, find_starts_with_selection true, find_inside_selected_lines false, check_spelling false, beautify_data "offer" (always, offer, never), spelling_language "en_US", spelling_passes [], spelling_additions [] |
| Suggestions | suggestions true, suggestion_delay 60, tab_takes_suggestion true, enter_takes_suggestion true, suggestion_file_limit 5000000, suggestion_order "settled" (best_first, settled, fixed), tab_expands_snippets true |
| Files | new_file_encoding "UTF-8", older_file_encoding "Western (Windows 1252)", language_by_ending {} (such as {"tpl":"html"}), new_file_line_ending "system" (system, unix, windows), trim_lines_on_save "never" (never, except_caret, always), end_with_newline_on_save false, save_when_leaving false, keep_unsaved_text true, reopen_last_files true, follow_changes_on_disk true, large_file_limit 33554432, own_file_types [], hidden_files [".DS_Store","Thumbs.db","desktop.ini","*.o","*.obj","*.a","*.lib","*.so","*.dylib","*.dll","*.exe","*.pdb","*.class","*.pyc","*.swp"], hidden_folders ["node_modules","target","dist","build/cache",".venv","__pycache__",".git",".hg",".svn"], unsearched_files ["*.pdf","*.zip","*.gz","*.7z","*.png","*.jpg","*.jpeg","*.gif","*.webp","*.ico","*.woff","*.woff2","*.ttf","*.otf","*.mp3","*.mp4","*.mov","*.psd","*.db"], index_project true, use_gitignore false |
| Window | side_bar true, side_bar_width 232, tab_bar true, tab_close_buttons true, status_bar true, menu_bar true, click_previews_file true, tint_unsaved_tabs false, tab_width 180, git_colors true, change_marks true, status_position true, status_encoding false, status_line_ending false, status_indent true, status_language true, errors_beside_lines true, hover_shows_definitions true, language_servers "when_asked" (when_asked, with_project, off; a project can only keep them off), language_server_commands {} (such as {"python":"pylsp --verbose"}; not from a project), last_tab_closes_window false, build_opens_panel true, build_saves_first "file" (none, file, all), key_scheme "notebrace" (notebrace, vscode, sublime, vim; not from a project), vim_ctrl_keys true, vim_clipboard false, vim_leave_insert "" (or letters such as "jk"; the three count with the scheme vim) |
