# Security

## Reporting a problem

Please do not open an issue for a security problem. On the page of this repository on GitHub choose
**Security**, then **Report a vulnerability**. Only the maintainers can read what you write there.

Say which version it is, on which system, and how to make it happen. You get an answer there, and your name
in the notes of the repaired version if you like.

Repairs go into the newest version. Older ones get none.

## What NoteBrace does that matters here

**The network.** NoteBrace makes no connection to the internet: it does not look for updates, reports
nothing to anybody and loads nothing.

**The control channel.** While the app runs, it listens on a free port of this computer (127.0.0.1) so that
the command `notebrace` can reach it. Other computers cannot connect. Whoever connects has to show a key
first, within ten seconds. The key is new for every start, 64 digits long, and lies in the settings folder
in a file that only you can read; on macOS and Linux a key file that others could read is refused. With the
key one can do whatever you can do in the window: read the open texts, change files, and run builds. A
program that runs as you can read the key. It could also do all that without NoteBrace, so this is not a
problem to report. Somebody else getting in is one.

**Builds.** A build is a command that runs as you, as if you had typed it into a terminal. It starts only
when you ask for it. Builds can come with a project, in its `.notebrace-project` file: look at what a
stranger's project runs before you run it. Opening a folder or a project starts no build.

**Language servers.** A language server is a program of its own that reads your project, and may run code of it,
such as build scripts. NoteBrace starts one the first time you ask for a definition or an implementation in a
project, and only a program that is in your `PATH` or that you named in your own settings. A project cannot name one
or have it started. The setting `language_servers` turns them off. Files that commonly hold secrets, such as `.env`,
are not sent to it.

**Beautify.** For C, C++, C#, Java and Rust it starts your `clang-format` or `rustfmt`, if one is in your `PATH`, never
one that lies in the project. The text goes to it directly, not through a file. These programs read their own settings
files in the project, which can change how the code looks; NoteBrace takes the result only when it says the same as before.

**Secrets on the screen.** "Hide secrets" is for people who watch your screen, not a protection of the files: they
keep their values, and so do copies. It finds what is commonly secret and cannot find everything; the README says what
it looks for, and where it looks at less in very large files. A project cannot turn it off. A common kind of secret that
shows although it should not, or anything that tells how long one is, is worth a report.

**Git.** For the marks beside changed lines and the status of files NoteBrace runs your `git` in the folder
you open, only to read. It turns off the file system monitor, which a repository could point at any program.
Git itself may still run filters that its configuration names.

**Files.** A saved file is written beside the old one first and then takes its place, so a crash leaves the
old one or the new one. Where a folder does not allow that, copies of both are kept until the new one is
complete. Text you have not saved is kept in the settings folder, not encrypted; on macOS and Linux only you
can read it. The log is there too and can name files you opened.
