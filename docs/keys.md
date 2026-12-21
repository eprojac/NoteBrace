# Keys

NoteBrace comes with four key schemes. Choose one in Settings > Key Scheme: its own, which you have unless you choose
another, or the keys you know from VS Code, Sublime Text or Vim. The names of these editors belong to their owners,
and NoteBrace is not connected with them.

The table has every key there is: one row is one thing to learn. Whatever else NoteBrace can do is in the menus and in
the list of all commands, and you can give it a key in your own key file.

An empty cell means that the scheme has no key for it, mostly because that editor has none or cannot do it. The other
way round, a scheme has NoteBrace's own key for a few things that its editor has no key for; the key files say which.

The system or the keyboard may have another use for a key:

- A Mac laptop needs Fn for the F keys.
- On a Mac, four keys of VS Code, `⌥Z`, `⌥⇧A`, `⌥⇧F` and `⌥⇧I`, type a sign on some keyboards. In its scheme they are
  keys.
- A Mac shows all windows with `⌃⇧↑` and `⌃⇧↓`, which Sublime Text has for carets above and below. System Settings >
  Keyboard > Keyboard Shortcuts > Mission Control switches that off.
- On Linux, GNOME keeps `Ctrl+Alt+Shift+Down` and `Alt+F5` of VS Code's scheme, and KDE `Ctrl+F2` and `Alt+F3` of
  Sublime Text's.
- Where `[` and `]` need AltGr or Option, as on a German keyboard, `Tab` and `Shift+Tab` indent selected lines too.
- Where one types Chinese, `Ctrl+Space` may belong to the input method. `Ctrl+I` suggests too; in Sublime Text's scheme
  only `Alt+/` on Linux does.

The keys of Vim itself are below. They need no Command key on a Mac; on Windows and Linux Vim has most letters with
Ctrl, so the app wants Shift with them.

The tables are written from the key files in `crates/config/data/keys`. [CONTRIBUTING.md](../CONTRIBUTING.md) says how.

| | NoteBrace<br>macOS | NoteBrace<br>Windows, Linux | VS Code<br>macOS | VS Code<br>Windows, Linux | Sublime Text<br>macOS | Sublime Text<br>Windows, Linux | Vim<br>macOS | Vim<br>Windows, Linux |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| **Files** | | | | | | | | |
| New file | `⌘N` | `Ctrl+N` | `⌘N` | `Ctrl+N` | `⌘N` | `Ctrl+N` | `⌘N` | `Ctrl+Shift+N` |
| Open | `⌘O` | `Ctrl+O` | `⌘O` | `Ctrl+O` | `⌘O` | `Ctrl+O` | `⌘O` | `Ctrl+Shift+O` |
| Save | `⌘S` | `Ctrl+S` | `⌘S` | `Ctrl+S` | `⌘S` | `Ctrl+S` | `⌘S` | `Ctrl+S` |
| Save as | `⇧⌘S` | `Ctrl+Shift+S` | `⇧⌘S` | `Ctrl+Shift+S` | `⇧⌘S` | `Ctrl+Shift+S` | | |
| Close | `⌘W` | `Ctrl+W` | `⌘W` | `Ctrl+W` | `⌘W` | `Ctrl+W` | `⌘W` | `Ctrl+Shift+W` |
| Open the file closed last again | `⇧⌘T` | `Ctrl+Shift+T` | `⇧⌘T` | `Ctrl+Shift+T` | `⇧⌘T` | `Ctrl+Shift+T` | `⇧⌘T` | `Ctrl+Shift+T` |
| New window | `⇧⌘N` | `Ctrl+Shift+N` | `⇧⌘N` | `Ctrl+Shift+N` | `⇧⌘N` | `Ctrl+Shift+N` | `⇧⌘N` | |
| Quit | `⌘Q` | `Ctrl+Q` (Linux) | `⌘Q` | `Ctrl+Q` (Linux) | `⌘Q` | `Ctrl+Q` (Linux) | `⌘Q` | |
| **Editing** | | | | | | | | |
| Undo, redo | `⌘Z` `⇧⌘Z` | `Ctrl+Z` `Ctrl+Y` (Windows), `Ctrl+Z` `Ctrl+Shift+Z` (Linux) | `⌘Z` `⇧⌘Z` | `Ctrl+Z` `Ctrl+Y` `Ctrl+Shift+Z` | `⌘Z` `⇧⌘Z` | `Ctrl+Z` `Ctrl+Shift+Z` `Ctrl+Y` | | |
| Cut | `⌘X` | `Ctrl+X` `Shift+Delete` | `⌘X` | `Ctrl+X` `Shift+Delete` | `⌘X` | `Ctrl+X` `Shift+Delete` | `⌘X` | `Ctrl+Shift+X` |
| Copy | `⌘C` | `Ctrl+C` | `⌘C` | `Ctrl+C` | `⌘C` | `Ctrl+C` | `⌘C` | `Ctrl+Shift+C` |
| Paste | `⌘V` | `Ctrl+V` | `⌘V` | `Ctrl+V` | `⌘V` | `Ctrl+V` | `⌘V` | `Ctrl+Shift+V` |
| Paste and indent | `⇧⌘V` | `Ctrl+Shift+V` | | | `⇧⌘V` | `Ctrl+Shift+V` | | |
| Delete to the start, the end of the word | `⌥⌫` `⌥⌦` | `Ctrl+Backspace` `Ctrl+Delete` | `⌥⌫` `⌥⌦` | `Ctrl+Backspace` `Ctrl+Delete` | `⌥⌫` `⌥⌦` | `Ctrl+Backspace` `Ctrl+Delete` | | |
| Delete to the start, the end of the line | `⌘⌫` `⌘⌦` | `Ctrl+Shift+Backspace` `Ctrl+Shift+Delete` | `⌘⌫` `⌘⌦` | `Ctrl+Shift+Backspace` `Ctrl+Shift+Delete` | `⌘⌫` `⌘⌦` | `Ctrl+Shift+Backspace` `Ctrl+Shift+Delete` | | |
| **Moving the caret** | | | | | | | | |
| By characters and lines; this and the next four rows select with Shift | `←` `→` `↑` `↓` | `Left` `Right` `Up` `Down` | `←` `→` `↑` `↓` | `Left` `Right` `Up` `Down` | `←` `→` `↑` `↓` | `Left` `Right` `Up` `Down` | `←` `→` `↑` `↓` | `Left` `Right` `Up` `Down` |
| By words | `⌥←` `⌥→` | `Ctrl+Left` `Ctrl+Right` | `⌥←` `⌥→` | `Ctrl+Left` `Ctrl+Right` | `⌥←` `⌥→` | `Ctrl+Left` `Ctrl+Right` | `⌥←` `⌥→` | `Ctrl+Left` `Ctrl+Right` |
| To the start, the end of the line | `⌘←` `Home` `⌘→` `End` | `Home` `End` | `⌘←` `Home` `⌘→` `End` | `Home` `End` | `⌘←` `Home` `⌘→` `End` | `Home` `End` | `⌘←` `Home` `⌘→` `End` | `Home` `End` |
| To the start, the end of the file | `⌘↑` `⌘↓` | `Ctrl+Home` `Ctrl+End` | `⌘↑` `⌘↓` | `Ctrl+Home` `Ctrl+End` | `⌘↑` `⌘↓` | `Ctrl+Home` `Ctrl+End` | `⌘↑` `⌘↓` | `Ctrl+Home` `Ctrl+End` |
| By pages | `Page Up` `Page Down` | `Page Up` `Page Down` | `Page Up` `Page Down` | `Page Up` `Page Down` | `Page Up` `Page Down` | `Page Up` `Page Down` | `Page Up` `Page Down` | `Page Up` `Page Down` |
| To the matching bracket | `⌃M` | `Ctrl+M` | `⇧⌘\` | `Ctrl+Shift+\` | `⌃M` | `Ctrl+M` | | |
| As in every text field of a Mac: start and end of the line, on, back, down, up, delete on, back and to the end, swap, put back | `⌃A` `⌃E` `⌃F` `⌃B` `⌃N` `⌃P` `⌃D` `⌃H` `⌃K` `⌃T` `⌃Y` | | `⌃A` `⌃E` `⌃F` `⌃B` `⌃N` `⌃P` `⌃D` `⌃H` `⌃K` `⌃T` `⌃Y` | | `⌃A` `⌃E` `⌃F` `⌃B` `⌃N` `⌃P` `⌃D` `⌃H` `⌃K` `⌃T` `⌃Y` | | | |
| **Selecting** | | | | | | | | |
| Everything | `⌘A` | `Ctrl+A` | `⌘A` | `Ctrl+A` | `⌘A` | `Ctrl+A` | `⌘A` | `Ctrl+Shift+A` |
| The line | `⌘L` | `Ctrl+L` | `⌘L` | `Ctrl+L` | `⌘L` | `Ctrl+L` | | |
| The word, then the next one like it | `⌘D` | `Ctrl+D` | `⌘D` | `Ctrl+D` | `⌘D` | `Ctrl+D` | | |
| Skip this one and take the next | `⌘K` | `Ctrl+K` | `⌘K ⌘D` | `Ctrl+K Ctrl+D` | `⌘K ⌘D` | `Ctrl+K Ctrl+D` | | |
| All that are the same | `⇧⌘L` | `Ctrl+Shift+L` | `⇧⌘L` | `Ctrl+Shift+L` | `⌃⌘G` | `Alt+F3` | | |
| A caret on each selected line | `⌥⌘S` | `Alt+Shift+S` | `⌥⇧I` | `Alt+Shift+I` | `⇧⌘L` | `Ctrl+Shift+L` | | |
| One more caret above, below | `⌥⌘↑` `⌥⌘↓` | `Alt+Shift+Up` `Alt+Shift+Down` | `⌥⌘↑` `⌥⌘↓` | `Ctrl+Alt+Up` `Ctrl+Alt+Down` (Windows), `Alt+Shift+Up` `Alt+Shift+Down` (Linux) | `⌃⇧↑` `⌃⇧↓` | `Ctrl+Alt+Up` `Ctrl+Alt+Down` (Windows), `Alt+Shift+Up` `Alt+Shift+Down` (Linux) | | |
| Grow the selection | `⇧⌘E` | `Ctrl+Shift+E` | `⌃⇧⌘→` | `Alt+Shift+Right` | `⇧⌘A` | `Ctrl+Shift+A` | | |
| Back to what was selected before | `⌘U` | `Ctrl+U` | `⌘U` `⌃⇧⌘←` | `Ctrl+U` `Alt+Shift+Left` | `⌘U` | `Ctrl+U` | | |
| **Lines and text** | | | | | | | | |
| Indent, unindent | `⌘]` `⌘[` | `Ctrl+]` `Ctrl+[` | `⌘]` `⌘[` | `Ctrl+]` `Ctrl+[` | `⌘]` `⌘[` | `Ctrl+]` `Ctrl+[` | | |
| Move the line up, down | `⌥↑` `⌥↓` | `Alt+Up` `Alt+Down` | `⌥↑` `⌥↓` | `Alt+Up` `Alt+Down` | `⌃⌘↑` `⌃⌘↓` | `Ctrl+Shift+Up` `Ctrl+Shift+Down` | | |
| Duplicate | `⇧⌘D` | `Ctrl+Shift+D` | `⌥⇧↓` | `Alt+Shift+Down` (Windows), `Ctrl+Alt+Shift+Down` (Linux) | `⇧⌘D` | `Ctrl+Shift+D` | | |
| Delete the line | `⇧⌘K` | `Ctrl+Shift+K` | `⇧⌘K` | `Ctrl+Shift+K` | `⌃⇧K` | `Ctrl+Shift+K` | | |
| Join with the next line | `⇧⌘J` | `Ctrl+Shift+J` | `⌃J` | | `⇧⌘J` | `Ctrl+Shift+J` | | |
| New line below, above | `⌘↩` `⇧⌘↩` | `Ctrl+Enter` `Ctrl+Shift+Enter` | `⌘↩` `⇧⌘↩` | `Ctrl+Enter` `Ctrl+Shift+Enter` | `⌘↩` `⇧⌘↩` | `Ctrl+Enter` `Ctrl+Shift+Enter` | | |
| Comment, or no longer | `⌘/` | `Ctrl+/` | `⌘/` | `Ctrl+/` | `⌘/` | `Ctrl+/` | | |
| Block comment, or no longer | `⌥⌘/` | `Ctrl+Shift+/` | `⌥⇧A` | `Alt+Shift+A` (Windows), `Ctrl+Shift+A` (Linux) | `⌥⌘/` | `Ctrl+Shift+/` | | |
| Beautify: lay out data and code | `⌥⌘J` | `Alt+Shift+J` | `⌥⇧F` | `Alt+Shift+F` (Windows), `Ctrl+Shift+I` (Linux) | `⌥⌘J` | `Alt+Shift+J` | | |
| Capital letters, small letters | `⌥⇧⌘U` `⌥⌘U` | `Alt+Shift+U` `Alt+U` | `⌥⇧⌘U` `⌥⌘U` | `Alt+Shift+U` `Alt+U` | `⌘K ⌘U` `⌘K ⌘L` | `Ctrl+K Ctrl+U` `Ctrl+K Ctrl+L` | | |
| **Finding** | | | | | | | | |
| Find | `⌘F` | `Ctrl+F` | `⌘F` | `Ctrl+F` | `⌘F` | `Ctrl+F` | | |
| Replace | `⌥⌘F` | `Ctrl+H` | `⌥⌘F` | `Ctrl+H` | `⌥⌘F` | `Ctrl+H` | | |
| Find in files | `⇧⌘F` | `Ctrl+Shift+F` | `⇧⌘F` | `Ctrl+Shift+F` | `⇧⌘F` | `Ctrl+Shift+F` | `⇧⌘F` | `Ctrl+Shift+F` |
| Next, previous match | `⌘G` `⇧⌘G` | `F3` `Shift+F3` | `⌘G` `⇧⌘G` | `F3` `Shift+F3` | `⌘G` `⇧⌘G` | `F3` `Shift+F3` | | |
| Look for what is selected | `⌘E` | `Ctrl+E` | `⌘E` | | `⌘E` | `Ctrl+E` | | |
| In a find panel: patterns, upper and lower case, whole words | `⌥⌘R` `⌥⌘C` `⌥⌘W` | `Alt+R` `Alt+C` `Alt+W` | `⌥⌘R` `⌥⌘C` `⌥⌘W` | `Alt+R` `Alt+C` `Alt+W` | `⌥⌘R` `⌥⌘C` `⌥⌘W` | `Alt+R` `Alt+C` `Alt+W` | | |
| In a find panel: replace all | `⌥⌘↩` | `Ctrl+Alt+Enter` | `⌥⌘↩` | `Ctrl+Alt+Enter` | `⌃⌥↩` | `Ctrl+Alt+Enter` | | |
| In a find panel: select every match | `⌥↩` | `Alt+Enter` | `⌥↩` | `Alt+Enter` | `⌥↩` | `Alt+Enter` | | |
| **Going places** | | | | | | | | |
| File by name | `⌘P` | `Ctrl+P` | `⌘P` | `Ctrl+P` | `⌘P` | `Ctrl+P` | `⌘P` | `Ctrl+Shift+E` |
| Symbol in this file | `⇧⌘O` | `Ctrl+Shift+O` | `⇧⌘O` | `Ctrl+Shift+O` | `⌘R` | `Ctrl+R` | | |
| Symbol in the project | `⌘T` | `Ctrl+T` | `⌘T` | `Ctrl+T` | `⇧⌘R` | `Ctrl+Shift+R` | | |
| Line | `⌃G` | `Ctrl+G` | `⌃G` | `Ctrl+G` | `⌃G` | `Ctrl+G` | | |
| Definition | `F12` | `F12` | `F12` | `F12` | `F12` | `F12` | | |
| Implementation | `⌘F12` | `Ctrl+F12` | `⌘F12` | `Ctrl+F12` | | | | |
| Where it is used | `⇧F12` | `Shift+F12` | `⇧F12` | `Shift+F12` | `⇧F12` | `Shift+F12` | | |
| Back, forward | `⌃-` `⌃⇧-` | `Alt+Left` `Alt+Right` | `⌃-` `⌃⇧-` | `Alt+Left` `Alt+Right` (Windows), `Ctrl+Alt+-` `Ctrl+Shift+-` (Linux) | `⌃-` `⌃⇧-` | `Alt+-` `Alt+Shift+-` | | |
| Next, previous place found by a search or a build | `F4` `⇧F4` | `F4` `Shift+F4` | `F4` `F8` `⇧F4` `⇧F8` | `F4` `F8` `Shift+F4` `Shift+F8` | `F4` `⇧F4` | `F4` `Shift+F4` | | |
| Next, previous change | `F7` `⇧F7` | `F7` `Shift+F7` | `⌥F5` `⌥⇧F5` | `Alt+F5` `Alt+Shift+F5` | `⌃.` `⌃,` | `Ctrl+.` `Ctrl+,` | | |
| Bookmark, or no longer | `⇧⌘M` | `Ctrl+Shift+M` | | | `⌘F2` | `Ctrl+F2` | | |
| Next, previous bookmark | `F2` `⇧F2` | `F2` `Shift+F2` | | | `F2` `⇧F2` | `F2` `Shift+F2` | | |
| **Tabs and panes** | | | | | | | | |
| Next, previous tab | `⇧⌘]` `⇧⌘[` | `Ctrl+Page Down` `Ctrl+Page Up` | `⇧⌘]` `⇧⌘[` | `Ctrl+Page Down` `Ctrl+Page Up` | `⇧⌘]` `⇧⌘[` | `Ctrl+Page Down` `Ctrl+Page Up` | `⇧⌘]` `⇧⌘[` | `Ctrl+Page Down` `Ctrl+Page Up` |
| The tab used last, the other way round | `⌃⇥` `⌃⇧⇥` | `Ctrl+Tab` `Ctrl+Shift+Tab` | `⌃⇥` `⌃⇧⇥` | `Ctrl+Tab` `Ctrl+Shift+Tab` | `⌃⇥` `⌃⇧⇥` | `Ctrl+Tab` `Ctrl+Shift+Tab` | | |
| Tabs by number; 9 is the last one | `⌘1 … ⌘9` | `Alt+1 … Alt+9` | `⌃1 … ⌃9` | `Alt+1 … Alt+9` | `⌘1 … ⌘9` | `Alt+1 … Alt+9` | | |
| Two panes side by side; the second key goes back to one | `⌘\` | `Ctrl+\` | `⌘\` | `Ctrl+\` | `⌥⌘2` `⌥⌘1` | `Alt+Shift+2` `Alt+Shift+1` | | |
| Next, previous pane | `F6` `⇧F6` | `F6` `Shift+F6` | `⌘K ⌘→` `⌘K ⌘←` | `Ctrl+K Ctrl+Right` `Ctrl+K Ctrl+Left` | `⌘K ⌘→` `⌘K ⌘←` | `Ctrl+K Ctrl+Right` `Ctrl+K Ctrl+Left` | | |
| Panes by number | | | `⌘1 … ⌘8` | `Ctrl+1 … Ctrl+8` | `⌃1 … ⌃9` | `Ctrl+1 … Ctrl+9` | | |
| **What is shown** | | | | | | | | |
| Side bar | `⌘B` | `Ctrl+B` | `⌘B` | `Ctrl+B` | `⌘K ⌘B` | `Ctrl+K Ctrl+B` | `⌘B` | `Ctrl+Shift+B` |
| Keyboard into the side bar | `⌘0` | `Ctrl+0` | `⇧⌘E` | `Ctrl+Shift+E` | `⌃0` | `Ctrl+0` | | |
| Panel below the text | `` ⌃` `` | `` Ctrl+` `` | `⌘J` | `Ctrl+J` | `` ⌃` `` | `` Ctrl+` `` | `` ⌃` `` | `` Ctrl+` `` |
| Full screen | `⌃⌘F` | `F11` | `⌃⌘F` | `F11` | `⌃⌘F` | `F11` | `⌃⌘F` | `F11` |
| Larger, smaller text | `⌘=` `⌘+` `⌘-` | `Ctrl+=` `Ctrl++` `Ctrl+-` | `⌘=` `⌘+` `⌘-` | `Ctrl+=` `Ctrl++` `Ctrl+-` | `⌘=` `⌘+` `⌘-` | `Ctrl+=` `Ctrl++` `Ctrl+-` | `⌘=` `⌘+` `⌘-` | `Ctrl+=` `Ctrl++` `Ctrl+-` |
| Wrap long lines | `⌥⌘Z` | `Alt+Z` | `⌥Z` | `Alt+Z` | `⌥⌘Z` | `Alt+Z` | | |
| Hide secrets | `⇧⌘H` | `Ctrl+Shift+H` | | | `⇧⌘H` | | | |
| Fold, unfold | `⌥⌘[` `⌥⌘]` | `Ctrl+Shift+[` `Ctrl+Shift+]` | `⌥⌘[` `⌥⌘]` | `Ctrl+Shift+[` `Ctrl+Shift+]` | `⌥⌘[` `⌥⌘]` | `Ctrl+Shift+[` `Ctrl+Shift+]` | | |
| Fold, unfold everything | `⌥⇧⌘[` `⌥⇧⌘]` | `Alt+Shift+[` `Alt+Shift+]` | `⌘K ⌘0` `⌘K ⌘J` | `Ctrl+K Ctrl+0` `Ctrl+K Ctrl+J` | `⌘K ⌘1` `⌘K ⌘0` | `Ctrl+K Ctrl+1` `Ctrl+K Ctrl+0` | | |
| **Tools** | | | | | | | | |
| List of all commands | `⇧⌘P` | `Ctrl+Shift+P` | `⇧⌘P` `F1` | `Ctrl+Shift+P` `F1` | `⇧⌘P` | `Ctrl+Shift+P` | `⇧⌘P` | `Ctrl+Shift+P` |
| Suggest | `⌃Space` `⌥⎋` | `Ctrl+Space` `Ctrl+I` | `⌃Space` `⌥⎋` | `Ctrl+Space` `Ctrl+I` | `⌃Space` `⌥⎋` | `Ctrl+Space` (Windows), `Ctrl+Space` `Alt+/` (Linux) | | |
| Build | `⇧⌘B` | `Ctrl+Shift+B` | `⇧⌘B` | `Ctrl+Shift+B` | `⌘B` | `Ctrl+B` | | |
| Stop the build | `⌃C` | `Ctrl+Break` | `⌃C` | `Ctrl+Break` | `⌃C` | `Ctrl+Break` | | |
| Record a macro, play it | `F8` `⇧F8` | `F8` `Shift+F8` | | | `⌃Q` `⌃⇧Q` | `Ctrl+Q` `Ctrl+Shift+Q` (Windows), `Ctrl+Alt+Q` `Ctrl+Alt+Shift+Q` (Linux) | | |
| Settings | `⌘,` | `Ctrl+,` | `⌘,` | `Ctrl+,` | `⌘,` | | `⌘,` | `Ctrl+,` |
| Keys: the list, or your own file | `⇧⌘,` | `Ctrl+Shift+,` | `⌘K ⌘S` | `Ctrl+K Ctrl+S` | `⇧⌘,` | `Ctrl+Shift+,` | | |
| Help | | `F1` | | | | `F1` | | |

## Vim's own keys

| | |
| --- | --- |
| **Move** | |
| `h j k l` | left, down, up, right |
| `w b e` | to the next word, back a word, to the end of the word; W B E take everything between blanks as a word |
| `0 ^ $` | to the start of the line, its first character, its end |
| `gg G {n}G` | to the first line, the last one, line n |
| `{ }` | a paragraph back, forward |
| `%` | to the other bracket of a pair |
| `f{char} t{char}` | to a character in the line, or up to it; F T go back; ; and , do it again, or the other way |
| `H M L` | to the first, middle, last line in the window |
| `gj gk` | down and up by rows, where lines wrap |
| `Ctrl+D Ctrl+U` | half a window down, up |
| `Ctrl+F Ctrl+B` | a window down, up |
| `zt zz zb` | scroll so that the line is at the top, in the middle, at the bottom |
| **Search and go** | |
| `/{pattern} ?{pattern}` | search forward, back |
| `n N` | the next match, the one before it |
| `* #` | the word at the cursor again, forward, back |
| `gd` | to where the name at the cursor is defined |
| `m{a-z}` | set a mark; A to Z work across files |
| `` '{mark} `{mark} `` | to the line of a mark, to its exact place; '' goes back to before the last jump |
| `Ctrl+O Ctrl+I` | to the place before the last jump, and forward again |
| **Change** | |
| `d c y` | delete, change, copy: with a motion or a text object after it, or twice for whole lines |
| `> < =` | indent, take indentation away, indent as the code asks for |
| `gu gU g~` | to small letters, to capitals, the other case |
| `gc` | turn lines into comments and back |
| `D C Y` | delete, change to the end of the line; copy the line |
| `x X s S` | delete a character, the one before; replace a character, a line by typing |
| `r{char} R` | replace one character, go on replacing |
| `J ~` | join with the next line; the other case for one character |
| `p P` | put what was copied or deleted after the cursor, before it |
| `"{register}` | use a register for the next command: a to z, A to Z to add to it, 0 the last copy, + the clipboard, _ nothing |
| `Ctrl+A Ctrl+X` | add n to the next number in the line, take it away |
| `u Ctrl+R` | undo, redo |
| `.` | do the last change again |
| `q{a-z} q` | record keys, end recording |
| `@{a-z} @@` | play them, play the same again |
| **Text objects, after d c y and the like or while selecting** | |
| `iw aw` | a word, with the blanks after it; iW aW everything between blanks |
| `ip ap` | a paragraph, with the empty lines after it |
| `i" a"` | what is between quotes, with the quotes; also ' and ` |
| `i( a(` | what is between brackets, with the brackets; also { [ <, and b B for ( { |
| `it at` | what is between tags, with the tags |
| **Select** | |
| `v V Ctrl+V` | characters, whole lines, a block |
| `o` | go on at the other end |
| `gv` | select the same again |
| `I A` | type in front of each line of a block, behind it |
| `d c y > < ~ u U J r p` | work on what is selected |
| **Type** | |
| `i a I A` | before the cursor, after it, at the start of the line, at its end |
| `o O` | in a new line below, above |
| `Esc` | back to commands |
| `Ctrl+W Ctrl+U` | delete a word, all that was typed in the line |
| `Ctrl+R{register}` | put in what a register holds |
| `Ctrl+O` | one command, then go on typing |
| `Ctrl+T Ctrl+D` | indent the line, take indentation away |
| **Folds, tabs and panes** | |
| `za zo zc` | fold or unfold, unfold, fold |
| `zR zM` | unfold everything, fold everything |
| `gt gT {n}gt` | the next tab, the one before, tab n |
| `Ctrl+W, then h j k l w` | to another pane |
| `Ctrl+W, then s v` | the same text in a second pane |
| `Ctrl+W, then c` | close the pane |
| **Commands** | |
| `:w :w {file}` | save, save as |
| `:q :q!` | close, close without saving |
| `:wq :x` | save and close |
| `:wa :qa` | save everything, leave |
| `:e {file} :e!` | open a file, read this one again |
| `:bn :bp` | the next tab, the one before |
| `:sp :vs` | the same text, or a file, in a second pane |
| `:{n}` | to line n |
| `:s/old/new/` | replace in the line; g everything in it, i whatever the case, c ask each time |
| `:%s/old/new/g` | replace in the whole text; :2,5 and :'<,'> say which lines, also . $ 'a /pattern/ +1 |
| `:d` | delete lines |
| `:noh` | stop marking what was searched for |
| `:set nu` | switch a setting on; nonu off, nu! over, nu? tells; also rnu wrap ic list |
