---
title: Install
description: Take the file for your system from the releases on GitHub. Nothing needs an account, and nothing is sent anywhere.
---
## The files

The [releases](https://github.com/eprojac/NoteBrace/releases) hold a file for each system:

| System | File |
|---|---|
| macOS 11 or newer, Apple silicon | `NoteBrace-<version>.dmg`: open it and drag NoteBrace onto Applications; or `NoteBrace-<version>-macos-arm64.zip` to run it from any folder without installing |
| Ubuntu 22.04 or newer, Debian 12 or newer | `notebrace_<version>_amd64.deb`: `sudo apt install ./notebrace_<version>_amd64.deb` |
| Other Linux with glibc 2.35 or newer, or without an administrator | `notebrace-<version>-linux-x86_64.tar.gz`: unpack it and run `./install.sh` in its folder |
| Windows 10 or newer, 64 bits (x64) | `NoteBrace-<version>-windows-x64-setup.exe`, or the `.zip` to run it without installing |

The app for macOS is signed and checked by Apple. The installer for Windows is not signed, so Windows warns before it
runs: choose More info, then Run anyway. Every release lists the SHA-256 sums of its files.

> [!TIP]
> For other systems and processors, build it yourself: [Building it yourself](reference/building.html).

## The command `notebrace` {#command}

The command `notebrace` opens files [from a terminal](terminal.html). Where it is:

| Installed from | The command |
|---|---|
| `.dmg`, or the `.zip` for macOS | is inside the app; the two commands below make it known to your shell, with the folder of the app in place of `/Applications` |
| `.deb` | works at once |
| `.tar.gz` | is in `~/.local/bin`, which has to be in your `PATH`; many systems see to that when you log in again |
| `-setup.exe` | works in every terminal you open from then on |
| `.zip` for Windows | is `notebrace.exe` in the unpacked folder; add that folder to your `PATH` yourself |

```sh
sudo mkdir -p /usr/local/bin
sudo ln -s /Applications/NoteBrace.app/Contents/Resources/bin/notebrace \
  /usr/local/bin/notebrace
```

## Remove it

| Installed from | What to do |
|---|---|
| `.dmg`, or the `.zip` for macOS | move the app to the Trash, and `sudo rm /usr/local/bin/notebrace` if you made that link |
| `.deb` | `sudo apt remove notebrace` |
| `.tar.gz` | `./install.sh --remove` in the unpacked folder |
| `-setup.exe` | Apps in the settings of Windows |
| `.zip` for Windows | delete the folder; if you chose file types, run `notebrace-app.exe --unregister-file-kinds` in it first |

Your own settings stay in the folder named under [Settings](settings/index.html#folder).
