# Building NoteBrace

There are two ways: with Rust on your own computer, for working on it, and with Docker, for the packages
that other people install.

## From the source

It needs Rust 1.95 or newer, from <https://rustup.rs>; the Rust of a Linux distribution is often older. The
first build fetches the packages that `Cargo.lock` names from crates.io and GitHub.

| System | Also needed |
|---|---|
| macOS | Apple's command line tools: `xcode-select --install` |
| Ubuntu, Debian | `sudo apt install build-essential git pkg-config libfontconfig-dev` |
| Windows, 64 bits | the Microsoft C++ Build Tools, which the installer of Rust offers to fetch, and Git |

Then, in the folder of the source:

```sh
cargo run -p notebrace                 # the app
cargo run -p notebrace -- README.md    # the app with a file
cargo build --release -p notebrace -p notebrace-cli
```

The last one puts two programs into `target/release`: the app, `notebrace-app`, and the command
`notebrace`. The command looks for the app beside itself, so keep them in one folder. On a Mac, the app the
command is inside, or a `NoteBrace.app` beside it, comes first, then the installed `/Applications/NoteBrace.app`,
and only then `notebrace-app` beside the command; `NOTEBRACE_APP` names another app, which goes before all of them.

On Windows, Rust uses Microsoft's compiler unless told otherwise. The packages below are made with MinGW-w64
instead, so GitHub tests a build of the other kind.

To draw its window NoteBrace needs Metal on a Mac, Vulkan or OpenGL on Linux, and DirectX 12 or OpenGL on
Windows. An ordinary Windows launch requests a high-performance graphics adapter, but wgpu may select
a different compatible adapter. Linux and macOS still request a low-power adapter. Windows keeps the
previous preference handling if `WGPU_POWER_PREF`, `WGPU_BACKEND` or `WGPU_ADAPTER_NAME` is set:
an explicit power preference is left to wgpu; otherwise the request stays low-power.

On Linux these libraries are there on an ordinary desktop. A bare system also needs:

```sh
sudo apt install libegl1 libgl1-mesa-dri libvulkan1 mesa-vulkan-drivers \
  libx11-xcb1 libxcursor1 libxi6 libxkbcommon-x11-0 xdg-utils
```

## Variables

| Variable | What it does |
|---|---|
| `NOTEBRACE_HOME` | The folder for settings and unsaved text, in place of the usual one. With another folder a second NoteBrace runs beside the first and leaves your own settings alone. |
| `NOTEBRACE_APP` | The app that the command `notebrace` starts: a program, or on a Mac a `NoteBrace.app`. |
| `NOTEBRACE_BACKGROUND` | Set to `1`, the app starts behind the other windows and stays there, for tests and scripts. |
| `WGPU_BACKEND` | What to draw with: `vulkan`, `gl`, `metal` or `dx12`, or several with commas between them. Try `gl` when the window stays empty or does not open on Linux. |
| `WGPU_POWER_PREF` | Graphics adapter preference passed to wgpu: `low`, `high` or `none`. A preference is not a guarantee of which adapter is used. |

## Where NoteBrace keeps its files

| System | Folder |
|---|---|
| macOS | `~/Library/Application Support/NoteBrace` |
| Windows | `%APPDATA%\NoteBrace` |
| Linux | `$XDG_CONFIG_HOME/notebrace`, usually `~/.config/notebrace` |

Settings are in `User`, open windows and unsaved text in `Session`, and the log in `Logs`.

## Tests

```sh
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo fmt --all --check
packaging/check-names.sh
```

The tests of the window draw it without showing it, and need a graphics driver for that. The driver in
software of Mesa is enough, so `mesa-vulkan-drivers` makes them run without a graphics card. The tests of the
app start the real one: on a Mac and on Windows its window comes up behind the others. On Linux put
`xvfb-run -a -s -noreset` in front on a computer without a screen, or they are passed over.

| Variable | What it does in tests |
|---|---|
| `NOTEBRACE_SHOTS` | A folder that the tests of the window put their pictures into |
| `NOTEBRACE_LIGHT` | Set to anything: the pictures show the window in light mode |
| `NOTEBRACE_NEED_SCREEN` | Set to `1`, the tests of the app fail on a Linux without a screen instead of being passed over |
| `NOTEBRACE_NO_SCREEN` | Set to `1`, the tests of the app are passed over, for a Windows or a Mac that cannot draw |
| `CHAOS_SECS`, `CHAOS_SEED` | How long, and from which start, `cargo test -p notebrace-engine --test chaos` tries random commands |

GitHub runs all of this for every push to the main branch and every pull request, on macOS, Ubuntu and
Windows. It also checks that the oldest Rust named above still builds it, that the licences of all packages
are among those that `deny.toml` allows, and that no package has a known fault. To do the same:

```sh
cargo install cargo-deny --locked
cargo deny check advisories licenses sources
packaging/licences.py --check
```

## Packages for Linux and Windows

This needs only Docker with buildx. On Windows the script runs in the shell that comes with Git:

```sh
docker/build.sh linux      # a .deb and an archive, in dist/linux
docker/build.sh windows    # an installer and a .zip, in dist/windows
docker/build.sh all        # both
docker/build.sh try        # installs the Linux packages on fresh Ubuntu and Debian, uses the app, removes it
```

All of them run the tests first. `--no-tests` before the name leaves those out, `--only-tests` leaves out the
packages, and `CPUS=8` in front of the command limits how many processors it uses.

The packages for Linux are built on Ubuntu 22.04, because a program needs the C library it was built with or
a newer one, and for the kind of processor that Docker runs on. The name of another distribution goes at the
end: `docker/build.sh linux debian:12`. `try` takes names too; the packages have been tried on Ubuntu 22.04, 24.04 and
26.04 and on Debian 12 and 13.

The packages for Windows are built on Debian with MinGW-w64, and their tests run under Wine. These are always
64-bit Intel programs, so it is slow on a Mac with Apple silicon.

`docker/linux.Dockerfile` and `docker/windows.Dockerfile` say at the top which steps there are.

Wine is not Windows. Its DirectX, its file manager and its Recycle Bin are its own, so what has to do with
them has to be looked at on a real Windows.

## App and installers for macOS

These scripts run on a Mac and need Apple's command line tools besides Rust. They build for the kind of
processor they run on, and for macOS 11 or newer.

| Command | What it makes |
|---|---|
| `packaging/macos/package.sh` | `dist/NoteBrace.app`, with the command `notebrace` inside |
| `packaging/macos/disk-image.sh` | `dist/NoteBrace-<version>.dmg`, signed, for other Macs |
| `packaging/macos/disk-image.sh --unsigned` | `dist/NoteBrace-<version>-unsigned.dmg`, without a certificate |
| `packaging/macos/installer.sh` | `dist/NoteBrace-<version>.pkg`, which also puts the command `notebrace` into `/usr/local/bin`; the installer itself is never signed |
| `packaging/macos/icon.sh` | the icon files, after a change to `assets/app-icon/icon.svg` or `icon-small.svg` (the picture at 16 pixels); then `packaging/windows/icon.py` |

With `--as-is` the second to the fourth take the app that is in `dist` instead of building it again.

| Variable | What it does |
|---|---|
| `SIGN_IDENTITY` | The certificate to sign with, such as `Developer ID Application: ...`. `security find-identity -v -p codesigning` lists yours. Without one the app opens on the Mac that built it, and other Macs block it at first. |
| `NOTARY_PROFILE` | The login for Apple's check, saved once with `xcrun notarytool store-credentials`. With it `disk-image.sh` sends the app and the image to Apple, and other Macs open them without blocking them. |
| `DIST` | The folder for the results, in place of `dist` |
| `CARGO_TARGET_DIR` | The folder cargo builds in, in place of `target` |
| `CARGO_FLAGS` | More options for `cargo build` |

```sh
SIGN_IDENTITY="Developer ID Application: ..." NOTARY_PROFILE=... packaging/macos/disk-image.sh
```

A Mac that blocks an app without a certificate opens it after System Settings > Privacy & Security > Open
Anyway.

## For web pages

The editor for web pages, its npm package and the manual with the live demo:

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.129 --locked   # the version in Cargo.lock
packaging/web/build.sh                                      # into packaging/web/npm/dist
python3 site/make.py site/out --editor packaging/web/npm    # the manual with the demo, in site/out
```

[web.md](web.md) says how it is made and what it leaves out.

## Licence texts

Every package carries the licences of everything in it. `packaging/licences.sh TARGET FOLDER` gathers them,
for a target such as `x86_64-unknown-linux-gnu`; the scripts above call it. Use the Rust from rustup.rs for
builds you give to others: Homebrew's has only a part of the list of what is in Rust's own library, and
`disk-image.sh` refuses to sign an app made with it. `RUST_LICENCES` can name the full list instead, the file
`share/doc/rust/COPYRIGHT-library.html` of the same version from rustup.rs.

## Releases

1. Set the version in `Cargo.toml`, run `cargo check` so that `Cargo.lock` follows, and date the version in
   `CHANGELOG.md`. `packaging/web/build.sh` gives the version to the npm package in `packaging/web/npm`.
   The Linux packages give that date to software centres, and they are not made without it.
2. Compare the packages of the three systems with `THIRD-PARTY.md`; it has the command.
3. Push a tag such as `v0.1.0`. `.github/workflows/release.yml` builds the packages for Linux and Windows and
   makes a draft with the Linux packages and their sums. The unsigned Windows packages remain workflow
   artifacts for signing, not release assets. The macOS workflow build is only a check.
4. Build the signed disk image on a Mac, as above. Put the signed app beside it in a `.zip`, for those who run
   it without installing, and add both and their sums to the draft:

   ```sh
   cd dist
   ditto -c -k --norsrc --noextattr --keepParent NoteBrace.app NoteBrace-0.1.0-macos-arm64.zip
   gh release download v0.1.0 --pattern SHA256SUMS --clobber
   shasum -a 256 NoteBrace-0.1.0.dmg NoteBrace-0.1.0-macos-arm64.zip >>SHA256SUMS
   gh release upload v0.1.0 NoteBrace-0.1.0.dmg NoteBrace-0.1.0-macos-arm64.zip SHA256SUMS --clobber
   ```

5. Follow [Windows signing](../packaging/windows/SIGNING.md), test the signed installer and portable build,
   and add only the verified signed packages to the draft. Regenerate `SHA256SUMS` from all the final assets.
6. Check every platform's final downloads, replace the draft checklist with the release notes, and publish.
