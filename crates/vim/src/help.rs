//! The keys as a table for people.

type Keys = (&'static str, &'static str);

/// An area and its keys, each with what it does. `{n}` is a count, `{char}` any character.
const HELP: &[(&str, &[Keys])] = &[
    (
        "Move",
        &[
            ("h j k l", "left, down, up, right"),
            ("w b e", "to the next word, back a word, to the end of the word; W B E take everything between blanks as a word"),
            ("0 ^ $", "to the start of the line, its first character, its end"),
            ("gg G {n}G", "to the first line, the last one, line n"),
            ("{ }", "a paragraph back, forward"),
            ("%", "to the other bracket of a pair"),
            ("f{char} t{char}", "to a character in the line, or up to it; F T go back; ; and , do it again, or the other way"),
            ("H M L", "to the first, middle, last line in the window"),
            ("gj gk", "down and up by rows, where lines wrap"),
            ("Ctrl+D Ctrl+U", "half a window down, up"),
            ("Ctrl+F Ctrl+B", "a window down, up"),
            ("zt zz zb", "scroll so that the line is at the top, in the middle, at the bottom"),
        ],
    ),
    (
        "Search and go",
        &[
            ("/{pattern} ?{pattern}", "search forward, back"),
            ("n N", "the next match, the one before it"),
            ("* #", "the word at the cursor again, forward, back"),
            ("gd", "to where the name at the cursor is defined"),
            ("m{a-z}", "set a mark; A to Z work across files"),
            ("'{mark} `{mark}", "to the line of a mark, to its exact place; '' goes back to before the last jump"),
            ("Ctrl+O Ctrl+I", "to the place before the last jump, and forward again"),
        ],
    ),
    (
        "Change",
        &[
            ("d c y", "delete, change, copy: with a motion or a text object after it, or twice for whole lines"),
            ("> < =", "indent, take indentation away, indent as the code asks for"),
            ("gu gU g~", "to small letters, to capitals, the other case"),
            ("gc", "turn lines into comments and back"),
            ("D C Y", "delete, change to the end of the line; copy the line"),
            ("x X s S", "delete a character, the one before; replace a character, a line by typing"),
            ("r{char} R", "replace one character, go on replacing"),
            ("J ~", "join with the next line; the other case for one character"),
            ("p P", "put what was copied or deleted after the cursor, before it"),
            ("\"{register}", "use a register for the next command: a to z, A to Z to add to it, 0 the last copy, + the clipboard, _ nothing"),
            ("Ctrl+A Ctrl+X", "add n to the next number in the line, take it away"),
            ("u Ctrl+R", "undo, redo"),
            (".", "do the last change again"),
            ("q{a-z} q", "record keys, end recording"),
            ("@{a-z} @@", "play them, play the same again"),
        ],
    ),
    (
        "Text objects, after d c y and the like or while selecting",
        &[
            ("iw aw", "a word, with the blanks after it; iW aW everything between blanks"),
            ("ip ap", "a paragraph, with the empty lines after it"),
            ("i\" a\"", "what is between quotes, with the quotes; also ' and `"),
            ("i( a(", "what is between brackets, with the brackets; also { [ <, and b B for ( {"),
            ("it at", "what is between tags, with the tags"),
        ],
    ),
    (
        "Select",
        &[
            ("v V Ctrl+V", "characters, whole lines, a block"),
            ("o", "go on at the other end"),
            ("gv", "select the same again"),
            ("I A", "type in front of each line of a block, behind it"),
            ("d c y > < ~ u U J r p", "work on what is selected"),
        ],
    ),
    (
        "Type",
        &[
            ("i a I A", "before the cursor, after it, at the start of the line, at its end"),
            ("o O", "in a new line below, above"),
            ("Esc", "back to commands"),
            ("Ctrl+W Ctrl+U", "delete a word, all that was typed in the line"),
            ("Ctrl+R{register}", "put in what a register holds"),
            ("Ctrl+O", "one command, then go on typing"),
            ("Ctrl+T Ctrl+D", "indent the line, take indentation away"),
        ],
    ),
    (
        "Folds, tabs and panes",
        &[
            ("za zo zc", "fold or unfold, unfold, fold"),
            ("zR zM", "unfold everything, fold everything"),
            ("gt gT {n}gt", "the next tab, the one before, tab n"),
            ("Ctrl+W, then h j k l w", "to another pane"),
            ("Ctrl+W, then s v", "the same text in a second pane"),
            ("Ctrl+W, then c", "close the pane"),
        ],
    ),
    (
        "Commands",
        &[
            (":w :w {file}", "save, save as"),
            (":q :q!", "close, close without saving"),
            (":wq :x", "save and close"),
            (":wa :qa", "save everything, leave"),
            (":e {file} :e!", "open a file, read this one again"),
            (":bn :bp", "the next tab, the one before"),
            (":sp :vs", "the same text, or a file, in a second pane"),
            (":{n}", "to line n"),
            (":s/old/new/", "replace in the line; g everything in it, i whatever the case, c ask each time"),
            (":%s/old/new/g", "replace in the whole text; :2,5 and :'<,'> say which lines, also . $ 'a /pattern/ +1"),
            (":d", "delete lines"),
            (":noh", "stop marking what was searched for"),
            (":set nu", "switch a setting on; nonu off, nu! over, nu? tells; also rnu wrap ic list"),
        ],
    ),
];

/// Everything that means something here: an area, and in it keys and what they do.
pub fn help() -> &'static [(&'static str, &'static [(&'static str, &'static str)])] {
    HELP
}
