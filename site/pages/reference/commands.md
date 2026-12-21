Everything NoteBrace does is a command. A command runs from a menu, from a key, from the list of commands
({{Tools > All Commands}}), from a macro, or from a terminal: `notebrace --command text.upper`, and with arguments
`notebrace --command go.line '{"line": 120}'`.

The tables below follow the menus of a Mac. On Windows and Linux, Quit is at the end of the File menu and About at the
end of the Help menu; a Mac keeps both in the menu of the app. A few names differ, such as Show in File Explorer on
Windows and Show in File Manager on Linux for Show in Finder. The keys are those of NoteBrace's own
scheme: choose the system at the top of the page. [Keys of every scheme](reference/keys.html) has the other schemes.

> [!TIP]
> A command with arguments goes on a key in your key file, `{"keys": "super+alt+l", "run": "go.line", "with": {"line": 1}}`,
> or into a macro file in `User/macros/`: `[["lines.join", {}], ["text.upper", {}]]`.
