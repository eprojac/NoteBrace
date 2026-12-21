# Third-party software in NoteBrace

What NoteBrace is built from, and under which licences. Each build carries the full texts in
OTHERS.txt, which packaging/licences.py makes. [NOTICE](NOTICE) has those of the fonts in egui, and the OFL
texts lie beside the other fonts.

## Code it is built on

| What | Licence | Version | Used for |
|---|---|---|---|
| [WordCraft](https://github.com/storytold/wordcraft) | MIT OR Apache-2.0 | source copied and changed | command registry, file writer, key file of the control channel; the files say so at the place |
| [craft-libs](https://github.com/storytold/craft-libs) | MIT OR Apache-2.0 | `823197fcff9ec689f6e09abca9d6976f64f06f84` | keys, dialogs, clipboard, window handling, atomic writes, code pages, spelling |
| [egui, the storytold fork](https://github.com/storytold/egui) | MIT OR Apache-2.0 | `dab3e05b3ee4636814834c5d846e12ebcf133dc6` | drawing and input |
| [winit, the storytold fork](https://github.com/storytold/winit) | Apache-2.0 | `60d49bec0ab21a0f085dd0f89587771d42fdeda4` | windows and events |

## Fonts

| Font | Files | Copyright | Licence |
|---|---|---|---|
| Inter | `assets/fonts/Inter-Regular.ttf`, `Inter-SemiBold.ttf` (some glyphs left out) | 2016 The Inter Project Authors | OFL-1.1, `assets/fonts/OFL-Inter.txt` |
| JetBrains Mono | `assets/fonts/JetBrainsMono-Regular.ttf` | 2020 The JetBrains Mono Project Authors | OFL-1.1, `assets/fonts/OFL-JetBrainsMono.txt` |
| Hack | in egui's `epaint_default_fonts` | 2018 Source Foundry Authors; 2003 Bitstream, Inc. | MIT and Bitstream Vera, see NOTICE |
| Ubuntu Light | in egui's `epaint_default_fonts` | 2011 Canonical Ltd. | Ubuntu Font Licence 1.0, see NOTICE |
| egui icons, a part of emoji-icon-font | in egui's `epaint_default_fonts` | 2014 John Slegers | MIT, see NOTICE |

## Word list

The spelling of English words is checked against a dictionary installed on the computer, or against
the word list built into `craft-proof`: the Moby Hyphenator II list by Grady Ward, in the public
domain (Project Gutenberg eBook #3204), and a supplement by the WordCraft contributors (MIT OR
Apache-2.0). Building with `CRAFT_I18N_DIR` embeds more dictionaries, whose notices then have to be
added; WordCraft's NOTICE has them.

## Word model

The search in the settings finds words of a like meaning with a word model that is part of the program:

| What | Licence | Size | Made from |
|---|---|---|---|
| [potion-base by the Minish Lab](https://huggingface.co/minishlab) | MIT | potion-base-2M, 1.9 MB | distilled from [BAAI/bge-base-en-v1.5](https://huggingface.co/BAAI/bge-base-en-v1.5), MIT |

## Rust packages

What else is compiled into NoteBrace, as `Cargo.lock` names it. Where a package offers a choice, NoteBrace takes MIT,
and Apache-2.0 where MIT is not offered. `option-ext` (MPL-2.0) is used unchanged; its source is at
<https://crates.io/crates/option-ext/0.2.0>.

`packaging/licences.py --list` writes this list; run it when a dependency changes. Packages that only build or
test NoteBrace are not in it.

<!-- packages -->

| Package | Version | Licence | Part of the app for |
|---|---|---|---|
| [ab_glyph](https://crates.io/crates/ab_glyph/0.2.33) | 0.2.33 | Apache-2.0 | Linux |
| [ab_glyph_rasterizer](https://crates.io/crates/ab_glyph_rasterizer/0.1.10) | 0.1.10 | Apache-2.0 | Linux |
| [accesskit](https://crates.io/crates/accesskit/0.25.1) | 0.25.1 | MIT OR Apache-2.0 | all |
| [accesskit_atspi_common](https://crates.io/crates/accesskit_atspi_common/0.21.0) | 0.21.0 | MIT OR Apache-2.0 | Linux |
| [accesskit_consumer](https://crates.io/crates/accesskit_consumer/0.39.1) | 0.39.1 | MIT OR Apache-2.0 | macOS, Linux, Windows |
| [accesskit_macos](https://crates.io/crates/accesskit_macos/0.27.1) | 0.27.1 | MIT OR Apache-2.0 | macOS |
| [accesskit_unix](https://crates.io/crates/accesskit_unix/0.24.0) | 0.24.0 | MIT OR Apache-2.0 | Linux |
| [accesskit_windows](https://crates.io/crates/accesskit_windows/0.35.1) | 0.35.1 | MIT OR Apache-2.0 | Windows |
| [accesskit_winit](https://crates.io/crates/accesskit_winit/0.34.1) | 0.34.1 | Apache-2.0 | macOS, Linux, Windows |
| [adler2](https://crates.io/crates/adler2/2.0.1) | 2.0.1 | 0BSD OR MIT OR Apache-2.0 | all |
| [ahash](https://crates.io/crates/ahash/0.8.12) | 0.8.12 | MIT OR Apache-2.0 | all |
| [aho-corasick](https://crates.io/crates/aho-corasick/1.1.5) | 1.1.5 | Unlicense OR MIT | all |
| [alloc-no-stdlib](https://crates.io/crates/alloc-no-stdlib/3.0.0) | 3.0.0 | BSD-3-Clause | the web |
| [alloc-stdlib](https://crates.io/crates/alloc-stdlib/0.3.0) | 0.3.0 | BSD-3-Clause | the web |
| [allocator-api2](https://crates.io/crates/allocator-api2/0.2.21) | 0.2.21 | MIT OR Apache-2.0 | all |
| [anstream](https://crates.io/crates/anstream/1.0.1) | 1.0.1 | MIT OR Apache-2.0 | all |
| [anstyle](https://crates.io/crates/anstyle/1.0.15) | 1.0.15 | MIT OR Apache-2.0 | all |
| [anstyle-parse](https://crates.io/crates/anstyle-parse/1.0.1) | 1.0.1 | MIT OR Apache-2.0 | all |
| [anstyle-query](https://crates.io/crates/anstyle-query/1.1.6) | 1.1.6 | MIT OR Apache-2.0 | all |
| [anstyle-wincon](https://crates.io/crates/anstyle-wincon/3.0.12) | 3.0.12 | MIT OR Apache-2.0 | Windows |
| [anyhow](https://crates.io/crates/anyhow/1.0.105) | 1.0.105 | MIT OR Apache-2.0 | all |
| [arboard](https://crates.io/crates/arboard/3.7.0) | 3.7.0 | MIT OR Apache-2.0 | macOS, Linux, Windows |
| [arc-swap](https://crates.io/crates/arc-swap/1.9.5) | 1.9.5 | MIT OR Apache-2.0 | all |
| [arrayref](https://crates.io/crates/arrayref/0.3.9) | 0.3.9 | BSD-2-Clause | Linux |
| [arrayvec](https://crates.io/crates/arrayvec/0.7.8) | 0.7.8 | MIT OR Apache-2.0 | all |
| [as-raw-xcb-connection](https://crates.io/crates/as-raw-xcb-connection/1.0.1) | 1.0.1 | MIT OR Apache-2.0 | Linux |
| [ash](https://crates.io/crates/ash/0.38.0+1.3.281) | 0.38.0+1.3.281 | MIT OR Apache-2.0 | macOS, Linux, Windows |
| [async-broadcast](https://crates.io/crates/async-broadcast/0.7.2) | 0.7.2 | MIT OR Apache-2.0 | Linux |
| [async-channel](https://crates.io/crates/async-channel/2.5.0) | 2.5.0 | Apache-2.0 OR MIT | Linux |
| [async-executor](https://crates.io/crates/async-executor/1.14.1) | 1.14.1 | Apache-2.0 OR MIT | Linux |
| [async-io](https://crates.io/crates/async-io/2.6.0) | 2.6.0 | Apache-2.0 OR MIT | Linux |
| [async-lock](https://crates.io/crates/async-lock/3.4.2) | 3.4.2 | Apache-2.0 OR MIT | Linux |
| [async-process](https://crates.io/crates/async-process/2.5.0) | 2.5.0 | Apache-2.0 OR MIT | Linux |
| [async-recursion](https://crates.io/crates/async-recursion/1.2.0) | 1.2.0 | MIT OR Apache-2.0 | Linux |
| [async-signal](https://crates.io/crates/async-signal/0.2.14) | 0.2.14 | Apache-2.0 OR MIT | Linux |
| [async-task](https://crates.io/crates/async-task/4.7.1) | 4.7.1 | Apache-2.0 OR MIT | Linux |
| [async-trait](https://crates.io/crates/async-trait/0.1.92) | 0.1.92 | MIT OR Apache-2.0 | Linux |
| [atomic-waker](https://crates.io/crates/atomic-waker/1.1.2) | 1.1.2 | Apache-2.0 OR MIT | Linux |
| [atspi](https://crates.io/crates/atspi/0.29.0) | 0.29.0 | Apache-2.0 OR MIT | Linux |
| [atspi-common](https://crates.io/crates/atspi-common/0.13.0) | 0.13.0 | Apache-2.0 OR MIT | Linux |
| [atspi-proxies](https://crates.io/crates/atspi-proxies/0.13.0) | 0.13.0 | Apache-2.0 OR MIT | Linux |
| [attribute-derive](https://crates.io/crates/attribute-derive/0.10.5) | 0.10.5 | MIT OR Apache-2.0 | all |
| [attribute-derive-macro](https://crates.io/crates/attribute-derive-macro/0.10.5) | 0.10.5 | MIT | all |
| [bit-set](https://crates.io/crates/bit-set/0.10.0) | 0.10.0 | Apache-2.0 OR MIT | all |
| [bit-set](https://crates.io/crates/bit-set/0.8.0) | 0.8.0 | Apache-2.0 OR MIT | all |
| [bit-vec](https://crates.io/crates/bit-vec/0.8.0) | 0.8.0 | Apache-2.0 OR MIT | all |
| [bit-vec](https://crates.io/crates/bit-vec/0.9.1) | 0.9.1 | Apache-2.0 OR MIT | all |
| [bitflags](https://crates.io/crates/bitflags/1.3.2) | 1.3.2 | MIT OR Apache-2.0 | macOS |
| [bitflags](https://crates.io/crates/bitflags/2.13.2) | 2.13.2 | MIT OR Apache-2.0 | all |
| [block-buffer](https://crates.io/crates/block-buffer/0.10.4) | 0.10.4 | MIT OR Apache-2.0 | all |
| [block2](https://crates.io/crates/block2/0.5.1) | 0.5.1 | MIT | macOS |
| [block2](https://crates.io/crates/block2/0.6.2) | 0.6.2 | MIT | macOS |
| [blocking](https://crates.io/crates/blocking/1.7.0) | 1.7.0 | Apache-2.0 OR MIT | Linux |
| [boxcar](https://crates.io/crates/boxcar/0.2.14) | 0.2.14 | MIT | all |
| [brotli-decompressor](https://crates.io/crates/brotli-decompressor/6.3.1) | 6.3.1 | BSD-3-Clause OR MIT | the web |
| [bstr](https://crates.io/crates/bstr/1.14.0) | 1.14.0 | MIT OR Apache-2.0 | all |
| [bumpalo](https://crates.io/crates/bumpalo/3.20.3) | 3.20.3 | MIT OR Apache-2.0 | all |
| [bytemuck](https://crates.io/crates/bytemuck/1.25.2) | 1.25.2 | Zlib OR Apache-2.0 OR MIT | all |
| [bytemuck_derive](https://crates.io/crates/bytemuck_derive/1.12.1) | 1.12.1 | Zlib OR Apache-2.0 OR MIT | all |
| [byteorder-lite](https://crates.io/crates/byteorder-lite/0.1.0) | 0.1.0 | Unlicense OR MIT | all |
| [calendrical_calculations](https://crates.io/crates/calendrical_calculations/0.2.4) | 0.2.4 | Apache-2.0 | all |
| [calloop](https://crates.io/crates/calloop/0.13.0) | 0.13.0 | MIT | Linux |
| [calloop](https://crates.io/crates/calloop/0.14.5) | 0.14.5 | MIT | Linux |
| [calloop-wayland-source](https://crates.io/crates/calloop-wayland-source/0.3.0) | 0.3.0 | MIT | Linux |
| [calloop-wayland-source](https://crates.io/crates/calloop-wayland-source/0.4.2) | 0.4.2 | MIT | Linux |
| [camino](https://crates.io/crates/camino/1.2.6) | 1.2.6 | MIT OR Apache-2.0 | all |
| [castaway](https://crates.io/crates/castaway/0.2.4) | 0.2.4 | MIT | all |
| [cfg-if](https://crates.io/crates/cfg-if/1.0.5) | 1.0.5 | MIT OR Apache-2.0 | all |
| [cgl](https://crates.io/crates/cgl/0.3.2) | 0.3.2 | MIT  OR  Apache-2.0 | macOS |
| [chacha20](https://crates.io/crates/chacha20/0.10.2) | 0.10.2 | MIT OR Apache-2.0 | all |
| [char_str](https://crates.io/crates/char_str/0.0.2) | 0.0.2 | MIT | all |
| [chardetng](https://crates.io/crates/chardetng/1.0.0) | 1.0.0 | Apache-2.0 OR MIT | all |
| [chrono](https://crates.io/crates/chrono/0.4.45) | 0.4.45 | MIT OR Apache-2.0 | all |
| [clap](https://crates.io/crates/clap/4.6.10) | 4.6.10 | MIT OR Apache-2.0 | all |
| [clap_builder](https://crates.io/crates/clap_builder/4.6.10) | 4.6.10 | MIT OR Apache-2.0 | all |
| [clap_derive](https://crates.io/crates/clap_derive/4.6.9) | 4.6.9 | MIT OR Apache-2.0 | all |
| [clap_lex](https://crates.io/crates/clap_lex/1.1.2) | 1.1.2 | MIT OR Apache-2.0 | all |
| [clipboard-win](https://crates.io/crates/clipboard-win/5.4.3) | 5.4.3 | BSL-1.0 | Windows |
| [cobs](https://crates.io/crates/cobs/0.3.0) | 0.3.0 | MIT OR Apache-2.0 | all |
| [codespan-reporting](https://crates.io/crates/codespan-reporting/0.13.1) | 0.13.1 | Apache-2.0 | all |
| [collection_literals](https://crates.io/crates/collection_literals/1.0.3) | 1.0.3 | MIT | all |
| [color](https://crates.io/crates/color/0.3.3) | 0.3.3 | Apache-2.0 OR MIT | all |
| [color_quant](https://crates.io/crates/color_quant/1.1.0) | 1.1.0 | MIT | all |
| [colorchoice](https://crates.io/crates/colorchoice/1.0.6) | 1.0.6 | MIT OR Apache-2.0 | all |
| [compact_str](https://crates.io/crates/compact_str/0.10.0) | 0.10.0 | MIT | all |
| [concurrent-queue](https://crates.io/crates/concurrent-queue/2.5.0) | 2.5.0 | Apache-2.0 OR MIT | Linux |
| [core-foundation](https://crates.io/crates/core-foundation/0.9.4) | 0.9.4 | MIT OR Apache-2.0 | macOS |
| [core-foundation-sys](https://crates.io/crates/core-foundation-sys/0.8.7) | 0.8.7 | MIT OR Apache-2.0 | macOS |
| [core-graphics](https://crates.io/crates/core-graphics/0.23.2) | 0.23.2 | MIT OR Apache-2.0 | macOS |
| [core-graphics-types](https://crates.io/crates/core-graphics-types/0.1.3) | 0.1.3 | MIT OR Apache-2.0 | macOS |
| [core_detect](https://crates.io/crates/core_detect/1.0.0) | 1.0.0 | MIT OR Apache-2.0 | Linux, Windows |
| [core_maths](https://crates.io/crates/core_maths/0.1.1) | 0.1.1 | MIT | all |
| [countme](https://crates.io/crates/countme/3.0.1) | 3.0.1 | MIT OR Apache-2.0 | all |
| [cow-utils](https://crates.io/crates/cow-utils/0.1.3) | 0.1.3 | MIT | all |
| [cpufeatures](https://crates.io/crates/cpufeatures/0.2.17) | 0.2.17 | MIT OR Apache-2.0 | macOS, Linux, Windows |
| [cpufeatures](https://crates.io/crates/cpufeatures/0.3.2) | 0.3.2 | MIT OR Apache-2.0 | Linux, Windows |
| [crc32fast](https://crates.io/crates/crc32fast/1.5.2) | 1.5.2 | MIT OR Apache-2.0 | all |
| [crossbeam-channel](https://crates.io/crates/crossbeam-channel/0.5.17) | 0.5.17 | MIT OR Apache-2.0 | macOS |
| [crossbeam-deque](https://crates.io/crates/crossbeam-deque/0.8.8) | 0.8.8 | MIT OR Apache-2.0 | all |
| [crossbeam-epoch](https://crates.io/crates/crossbeam-epoch/0.9.21) | 0.9.21 | MIT OR Apache-2.0 | all |
| [crossbeam-queue](https://crates.io/crates/crossbeam-queue/0.3.14) | 0.3.14 | MIT OR Apache-2.0 | all |
| [crossbeam-utils](https://crates.io/crates/crossbeam-utils/0.8.23) | 0.8.23 | MIT OR Apache-2.0 | all |
| [crypto-common](https://crates.io/crates/crypto-common/0.1.7) | 0.1.7 | MIT OR Apache-2.0 | all |
| [css_dataset](https://crates.io/crates/css_dataset/0.4.1) | 0.4.1 | MIT | all |
| [cursor-icon](https://crates.io/crates/cursor-icon/1.2.0) | 1.2.0 | MIT OR Apache-2.0 OR Zlib | all |
| [dashmap](https://crates.io/crates/dashmap/6.2.1) | 6.2.1 | MIT | all |
| [derive-where](https://crates.io/crates/derive-where/1.7.0) | 1.7.0 | MIT OR Apache-2.0 | all |
| [digest](https://crates.io/crates/digest/0.10.7) | 0.10.7 | MIT OR Apache-2.0 | all |
| [dirs](https://crates.io/crates/dirs/7.0.0) | 7.0.0 | MIT OR Apache-2.0 | macOS, Linux, Windows |
| [dirs-sys](https://crates.io/crates/dirs-sys/0.5.0) | 0.5.0 | MIT OR Apache-2.0 | macOS, Linux, Windows |
| [dispatch](https://crates.io/crates/dispatch/0.2.0) | 0.2.0 | MIT | macOS |
| [dispatch2](https://crates.io/crates/dispatch2/0.3.1) | 0.3.1 | Zlib OR Apache-2.0 OR MIT | macOS |
| [displaydoc](https://crates.io/crates/displaydoc/0.2.7) | 0.2.7 | MIT OR Apache-2.0 | all |
| [dlib](https://crates.io/crates/dlib/0.5.3) | 0.5.3 | MIT | macOS, Linux |
| [document-features](https://crates.io/crates/document-features/0.2.12) | 0.2.12 | MIT OR Apache-2.0 | all |
| [downcast-rs](https://crates.io/crates/downcast-rs/1.2.1) | 1.2.1 | MIT OR Apache-2.0 | Linux |
| [dpi](https://crates.io/crates/dpi/0.1.2) | 0.1.2 | Apache-2.0 AND MIT | all |
| [dprint-core](https://crates.io/crates/dprint-core/0.67.4) | 0.67.4 | MIT | all |
| [drop_bomb](https://crates.io/crates/drop_bomb/0.1.5) | 0.1.5 | MIT OR Apache-2.0 | all |
| [dunce](https://crates.io/crates/dunce/1.0.5) | 1.0.5 | CC0-1.0 OR MIT-0 OR Apache-2.0 | all |
| [either](https://crates.io/crates/either/1.19.0) | 1.19.0 | MIT OR Apache-2.0 | all |
| [embedded-io](https://crates.io/crates/embedded-io/0.4.0) | 0.4.0 | MIT OR Apache-2.0 | all |
| [embedded-io](https://crates.io/crates/embedded-io/0.6.1) | 0.6.1 | MIT OR Apache-2.0 | all |
| [encoding_rs](https://crates.io/crates/encoding_rs/0.8.42) | 0.8.42 | (Apache-2.0 OR MIT) AND BSD-3-Clause | all |
| [endi](https://crates.io/crates/endi/1.1.1) | 1.1.1 | MIT | Linux |
| [enumflags2](https://crates.io/crates/enumflags2/0.7.12) | 0.7.12 | MIT OR Apache-2.0 | Linux |
| [enumflags2_derive](https://crates.io/crates/enumflags2_derive/0.7.12) | 0.7.12 | MIT OR Apache-2.0 | Linux |
| [equivalent](https://crates.io/crates/equivalent/1.0.2) | 1.0.2 | Apache-2.0 OR MIT | all |
| [errno](https://crates.io/crates/errno/0.3.14) | 0.3.14 | MIT OR Apache-2.0 | macOS, Linux |
| [error-code](https://crates.io/crates/error-code/3.4.0) | 3.4.0 | BSL-1.0 | Windows |
| [euclid](https://crates.io/crates/euclid/0.22.14) | 0.22.14 | MIT OR Apache-2.0 | all |
| [event-listener](https://crates.io/crates/event-listener/5.4.2) | 5.4.2 | Apache-2.0 OR MIT | Linux |
| [event-listener-strategy](https://crates.io/crates/event-listener-strategy/0.5.4) | 0.5.4 | Apache-2.0 OR MIT | Linux |
| [fancy-regex](https://crates.io/crates/fancy-regex/0.16.2) | 0.16.2 | MIT | all |
| [fastrand](https://crates.io/crates/fastrand/2.5.0) | 2.5.0 | Apache-2.0 OR MIT | Linux |
| [fax](https://crates.io/crates/fax/0.2.7) | 0.2.7 | MIT | all |
| [fdeflate](https://crates.io/crates/fdeflate/0.3.7) | 0.3.7 | MIT OR Apache-2.0 | all |
| [fearless_simd](https://crates.io/crates/fearless_simd/0.4.1) | 0.4.1 | Apache-2.0 OR MIT | all |
| [filetime](https://crates.io/crates/filetime/0.2.30) | 0.2.30 | MIT OR Apache-2.0 | all |
| [fixed_decimal](https://crates.io/crates/fixed_decimal/0.7.3) | 0.7.3 | Unicode-3.0 | all |
| [fixedbitset](https://crates.io/crates/fixedbitset/0.5.7) | 0.5.7 | MIT OR Apache-2.0 | Linux |
| [flate2](https://crates.io/crates/flate2/1.1.10) | 1.1.10 | MIT OR Apache-2.0 | all |
| [fmv-macos-events](https://crates.io/crates/fmv-macos-events/0.1.0) | 0.1.0 | MIT OR Apache-2.0 | macOS |
| [foldhash](https://crates.io/crates/foldhash/0.1.5) | 0.1.5 | Zlib | all |
| [foldhash](https://crates.io/crates/foldhash/0.2.0) | 0.2.0 | Zlib | all |
| [font-types](https://crates.io/crates/font-types/0.12.7) | 0.12.7 | MIT OR Apache-2.0 | all |
| [fontique](https://crates.io/crates/fontique/0.11.1) | 0.11.1 | Apache-2.0 OR MIT | all |
| [foreign-types](https://crates.io/crates/foreign-types/0.5.0) | 0.5.0 | MIT OR Apache-2.0 | macOS |
| [foreign-types-macros](https://crates.io/crates/foreign-types-macros/0.2.4) | 0.2.4 | MIT OR Apache-2.0 | macOS |
| [foreign-types-shared](https://crates.io/crates/foreign-types-shared/0.3.1) | 0.3.1 | MIT OR Apache-2.0 | macOS |
| [form_urlencoded](https://crates.io/crates/form_urlencoded/1.2.3) | 1.2.3 | MIT OR Apache-2.0 | macOS, Linux, Windows |
| [futures-core](https://crates.io/crates/futures-core/0.3.34) | 0.3.34 | MIT OR Apache-2.0 | Linux, the web |
| [futures-io](https://crates.io/crates/futures-io/0.3.34) | 0.3.34 | MIT OR Apache-2.0 | Linux |
| [futures-lite](https://crates.io/crates/futures-lite/2.6.1) | 2.6.1 | Apache-2.0 OR MIT | Linux |
| [futures-macro](https://crates.io/crates/futures-macro/0.3.34) | 0.3.34 | MIT OR Apache-2.0 | Linux, the web |
| [futures-task](https://crates.io/crates/futures-task/0.3.34) | 0.3.34 | MIT OR Apache-2.0 | Linux, the web |
| [futures-util](https://crates.io/crates/futures-util/0.3.34) | 0.3.34 | MIT OR Apache-2.0 | Linux, the web |
| [generic-array](https://crates.io/crates/generic-array/0.14.7) | 0.14.7 | MIT | all |
| [get-size-derive2](https://crates.io/crates/get-size-derive2/0.10.3) | 0.10.3 | MIT OR Apache-2.0 | all |
| [get-size2](https://crates.io/crates/get-size2/0.10.3) | 0.10.3 | MIT OR Apache-2.0 | all |
| [gethostname](https://crates.io/crates/gethostname/1.1.0) | 1.1.0 | Apache-2.0 | Linux |
| [getrandom](https://crates.io/crates/getrandom/0.3.4) | 0.3.4 | MIT OR Apache-2.0 | all |
| [gif](https://crates.io/crates/gif/0.14.2) | 0.14.2 | MIT OR Apache-2.0 | all |
| [glifo](https://crates.io/crates/glifo/0.3.0) | 0.3.0 | Apache-2.0 OR MIT | all |
| [glob](https://crates.io/crates/glob/0.3.4) | 0.3.4 | MIT OR Apache-2.0 | all |
| [globset](https://crates.io/crates/globset/0.4.22) | 0.4.22 | Unlicense OR MIT | all |
| [glow](https://crates.io/crates/glow/0.17.0) | 0.17.0 | MIT OR Apache-2.0 OR Zlib | all |
| [glutin](https://crates.io/crates/glutin/0.32.3) | 0.32.3 | Apache-2.0 | macOS, Linux, Windows |
| [glutin-winit](https://crates.io/crates/glutin-winit/0.5.0) | 0.5.0 | MIT | macOS, Linux, Windows |
| [glutin_egl_sys](https://crates.io/crates/glutin_egl_sys/0.7.1) | 0.7.1 | Apache-2.0 | Linux, Windows |
| [glutin_glx_sys](https://crates.io/crates/glutin_glx_sys/0.6.1) | 0.6.1 | Apache-2.0 | Linux |
| [glutin_wgl_sys](https://crates.io/crates/glutin_wgl_sys/0.6.1) | 0.6.1 | Apache-2.0 | Windows |
| [gpu-allocator](https://crates.io/crates/gpu-allocator/0.28.0) | 0.28.0 | MIT OR Apache-2.0 | macOS, Linux, Windows |
| [guillotiere](https://crates.io/crates/guillotiere/0.7.0) | 0.7.0 | MIT OR Apache-2.0 | all |
| [half](https://crates.io/crates/half/2.7.1) | 2.7.1 | MIT OR Apache-2.0 | all |
| [harfrust](https://crates.io/crates/harfrust/0.12.0) | 0.12.0 | MIT | all |
| [hashbrown](https://crates.io/crates/hashbrown/0.14.5) | 0.14.5 | MIT OR Apache-2.0 | all |
| [hashbrown](https://crates.io/crates/hashbrown/0.15.5) | 0.15.5 | MIT OR Apache-2.0 | all |
| [hashbrown](https://crates.io/crates/hashbrown/0.16.1) | 0.16.1 | MIT OR Apache-2.0 | macOS, Linux, Windows |
| [hashbrown](https://crates.io/crates/hashbrown/0.17.1) | 0.17.1 | MIT OR Apache-2.0 | all |
| [hashlink](https://crates.io/crates/hashlink/0.12.3) | 0.12.3 | MIT OR Apache-2.0 | all |
| [heck](https://crates.io/crates/heck/0.5.0) | 0.5.0 | MIT OR Apache-2.0 | all |
| [hex](https://crates.io/crates/hex/0.4.3) | 0.4.3 | MIT OR Apache-2.0 | Linux |
| [iana-time-zone](https://crates.io/crates/iana-time-zone/0.1.65) | 0.1.65 | MIT OR Apache-2.0 | macOS, Linux |
| [icu_calendar](https://crates.io/crates/icu_calendar/2.3.0) | 2.3.0 | Unicode-3.0 | all |
| [icu_collections](https://crates.io/crates/icu_collections/2.3.0) | 2.3.0 | Unicode-3.0 | all |
| [icu_datetime](https://crates.io/crates/icu_datetime/2.3.0) | 2.3.0 | Unicode-3.0 | all |
| [icu_decimal](https://crates.io/crates/icu_decimal/2.3.0) | 2.3.0 | Unicode-3.0 | all |
| [icu_locale_core](https://crates.io/crates/icu_locale_core/2.3.0) | 2.3.0 | Unicode-3.0 | all |
| [icu_locale_fallback](https://crates.io/crates/icu_locale_fallback/2.3.0) | 2.3.0 | Unicode-3.0 | all |
| [icu_locale_fallback_data](https://crates.io/crates/icu_locale_fallback_data/2.3.0) | 2.3.0 | Unicode-3.0 | all |
| [icu_normalizer](https://crates.io/crates/icu_normalizer/2.3.0) | 2.3.0 | Unicode-3.0 | all |
| [icu_normalizer_data](https://crates.io/crates/icu_normalizer_data/2.3.0) | 2.3.0 | Unicode-3.0 | all |
| [icu_pattern](https://crates.io/crates/icu_pattern/0.5.1) | 0.5.1 | Unicode-3.0 | all |
| [icu_plurals](https://crates.io/crates/icu_plurals/2.3.0) | 2.3.0 | Unicode-3.0 | all |
| [icu_properties](https://crates.io/crates/icu_properties/2.3.0) | 2.3.0 | Unicode-3.0 | all |
| [icu_properties_data](https://crates.io/crates/icu_properties_data/2.3.0) | 2.3.0 | Unicode-3.0 | all |
| [icu_provider](https://crates.io/crates/icu_provider/2.3.1) | 2.3.1 | Unicode-3.0 | all |
| [icu_provider_adapters](https://crates.io/crates/icu_provider_adapters/2.3.0) | 2.3.0 | Unicode-3.0 | all |
| [icu_provider_blob](https://crates.io/crates/icu_provider_blob/2.3.0) | 2.3.0 | Unicode-3.0 | all |
| [icu_time](https://crates.io/crates/icu_time/2.3.0) | 2.3.0 | Unicode-3.0 | all |
| [idna](https://crates.io/crates/idna/1.1.0) | 1.1.0 | MIT OR Apache-2.0 | macOS, Linux, Windows |
| [idna_adapter](https://crates.io/crates/idna_adapter/1.2.2) | 1.2.2 | Apache-2.0 OR MIT | macOS, Linux, Windows |
| [ignore](https://crates.io/crates/ignore/0.4.35) | 0.4.35 | Unlicense OR MIT | all |
| [image](https://crates.io/crates/image/0.25.10) | 0.25.10 | MIT OR Apache-2.0 | all |
| [image-webp](https://crates.io/crates/image-webp/0.2.5) | 0.2.5 | MIT OR Apache-2.0 | all |
| [indexmap](https://crates.io/crates/indexmap/2.14.2) | 2.14.2 | Apache-2.0 OR MIT | all |
| [inotify](https://crates.io/crates/inotify/0.11.5) | 0.11.5 | ISC | Linux |
| [inotify-sys](https://crates.io/crates/inotify-sys/0.1.8) | 0.1.8 | ISC | Linux |
| [interpolator](https://crates.io/crates/interpolator/0.5.0) | 0.5.0 | MIT OR Apache-2.0 | all |
| [intrusive-collections](https://crates.io/crates/intrusive-collections/0.10.3) | 0.10.3 | MIT OR Apache-2.0 | all |
| [inventory](https://crates.io/crates/inventory/0.3.27) | 0.3.27 | MIT OR Apache-2.0 | all |
| [is-macro](https://crates.io/crates/is-macro/0.3.8) | 0.3.8 | Apache-2.0 | all |
| [is_terminal_polyfill](https://crates.io/crates/is_terminal_polyfill/1.70.2) | 1.70.2 | MIT OR Apache-2.0 | all |
| [itertools](https://crates.io/crates/itertools/0.15.0) | 0.15.0 | MIT OR Apache-2.0 | all |
| [itoa](https://crates.io/crates/itoa/1.0.18) | 1.0.18 | MIT OR Apache-2.0 | all |
| [js-sys](https://crates.io/crates/js-sys/0.3.106) | 0.3.106 | MIT OR Apache-2.0 | the web |
| [keyboard-types](https://crates.io/crates/keyboard-types/0.8.3) | 0.8.3 | MIT OR Apache-2.0 | macOS |
| [khronos-egl](https://crates.io/crates/khronos-egl/6.0.0) | 6.0.0 | MIT OR Apache-2.0 | macOS, Linux, Windows |
| [kurbo](https://crates.io/crates/kurbo/0.13.1) | 0.13.1 | Apache-2.0 OR MIT | all |
| [lax-core](https://crates.io/crates/lax-core/0.3.0) | 0.3.0 | MIT | all |
| [lax-markup](https://crates.io/crates/lax-markup/0.3.2) | 0.3.2 | MIT | all |
| [libc](https://crates.io/crates/libc/0.2.191) | 0.2.191 | MIT OR Apache-2.0 | macOS, Linux, Windows |
| [libloading](https://crates.io/crates/libloading/0.8.9) | 0.8.9 | ISC | macOS, Linux, Windows |
| [libm](https://crates.io/crates/libm/0.2.16) | 0.2.16 | MIT | all |
| [linebender_resource_handle](https://crates.io/crates/linebender_resource_handle/0.1.1) | 0.1.1 | Apache-2.0 OR MIT | all |
| [linux-raw-sys](https://crates.io/crates/linux-raw-sys/0.12.1) | 0.12.1 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | Linux |
| [linux-raw-sys](https://crates.io/crates/linux-raw-sys/0.4.15) | 0.4.15 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | Linux |
| [litemap](https://crates.io/crates/litemap/0.8.3) | 0.8.3 | Unicode-3.0 | all |
| [litrs](https://crates.io/crates/litrs/1.0.0) | 1.0.0 | MIT OR Apache-2.0 | all |
| [lock_api](https://crates.io/crates/lock_api/0.4.14) | 0.4.14 | MIT OR Apache-2.0 | all |
| [lock_api](https://crates.io/crates/lock_api/0.5.0) | 0.5.0 | MIT OR Apache-2.0 | all |
| [log](https://crates.io/crates/log/0.4.34) | 0.4.34 | MIT OR Apache-2.0 | all |
| [malva](https://crates.io/crates/malva/0.16.2) | 0.16.2 | MIT | all |
| [manyhow](https://crates.io/crates/manyhow/0.11.4) | 0.11.4 | MIT OR Apache-2.0 | all |
| [manyhow-macros](https://crates.io/crates/manyhow-macros/0.11.4) | 0.11.4 | MIT OR Apache-2.0 | all |
| [markup_fmt](https://crates.io/crates/markup_fmt/0.28.0) | 0.28.0 | MIT | all |
| [matchit](https://crates.io/crates/matchit/0.9.2) | 0.9.2 | MIT AND BSD-3-Clause | all |
| [memchr](https://crates.io/crates/memchr/2.8.3) | 2.8.3 | Unlicense OR MIT | all |
| [memmap2](https://crates.io/crates/memmap2/0.9.11) | 0.9.11 | MIT OR Apache-2.0 | all |
| [miniz_oxide](https://crates.io/crates/miniz_oxide/0.8.9) | 0.8.9 | MIT OR Zlib OR Apache-2.0 | all |
| [miniz_oxide](https://crates.io/crates/miniz_oxide/0.9.1) | 0.9.1 | MIT OR Zlib OR Apache-2.0 | all |
| [mio](https://crates.io/crates/mio/1.2.4) | 1.2.4 | MIT | Linux |
| [moxcms](https://crates.io/crates/moxcms/0.8.1) | 0.8.1 | BSD-3-Clause OR Apache-2.0 | all |
| [muda](https://crates.io/crates/muda/0.21.2) | 0.21.2 | Apache-2.0 OR MIT | macOS |
| [multiversion_no_op](https://crates.io/crates/multiversion_no_op/1.0.0) | 1.0.0 | Apache-2.0 OR MIT | all |
| [naga](https://crates.io/crates/naga/30.0.1) | 30.0.1 | MIT OR Apache-2.0 | all |
| [naga-types](https://crates.io/crates/naga-types/30.0.1) | 30.0.1 | MIT OR Apache-2.0 | all |
| [nohash-hasher](https://crates.io/crates/nohash-hasher/0.2.0) | 0.2.0 | Apache-2.0 OR MIT | all |
| [nom](https://crates.io/crates/nom/8.0.0) | 8.0.0 | MIT | Linux |
| [nonmax](https://crates.io/crates/nonmax/0.5.5) | 0.5.5 | MIT OR Apache-2.0 | all |
| [notify](https://crates.io/crates/notify/9.0.0) | 9.0.0 | CC0-1.0 | macOS, Linux, Windows |
| [notify-types](https://crates.io/crates/notify-types/2.3.1) | 2.3.1 | MIT OR Apache-2.0 | macOS, Linux, Windows |
| [num-bigint](https://crates.io/crates/num-bigint/0.5.1) | 0.5.1 | MIT OR Apache-2.0 | all |
| [num-integer](https://crates.io/crates/num-integer/0.1.47) | 0.1.47 | MIT OR Apache-2.0 | all |
| [num-traits](https://crates.io/crates/num-traits/0.2.19) | 0.2.19 | MIT OR Apache-2.0 | all |
| [objc-sys](https://crates.io/crates/objc-sys/0.3.5) | 0.3.5 | MIT | macOS |
| [objc2](https://crates.io/crates/objc2/0.5.3) | 0.5.3 | MIT | macOS |
| [objc2](https://crates.io/crates/objc2/0.6.5) | 0.6.5 | MIT | macOS |
| [objc2-app-kit](https://crates.io/crates/objc2-app-kit/0.2.2) | 0.2.2 | MIT | macOS |
| [objc2-app-kit](https://crates.io/crates/objc2-app-kit/0.3.2) | 0.3.2 | Zlib OR Apache-2.0 OR MIT | macOS |
| [objc2-core-data](https://crates.io/crates/objc2-core-data/0.2.2) | 0.2.2 | MIT | macOS |
| [objc2-core-foundation](https://crates.io/crates/objc2-core-foundation/0.3.2) | 0.3.2 | Zlib OR Apache-2.0 OR MIT | macOS |
| [objc2-core-graphics](https://crates.io/crates/objc2-core-graphics/0.3.2) | 0.3.2 | Zlib OR Apache-2.0 OR MIT | macOS |
| [objc2-core-image](https://crates.io/crates/objc2-core-image/0.2.2) | 0.2.2 | MIT | macOS |
| [objc2-core-services](https://crates.io/crates/objc2-core-services/0.3.2) | 0.3.2 | Zlib OR Apache-2.0 OR MIT | macOS |
| [objc2-core-text](https://crates.io/crates/objc2-core-text/0.3.2) | 0.3.2 | Zlib OR Apache-2.0 OR MIT | macOS |
| [objc2-encode](https://crates.io/crates/objc2-encode/4.1.0) | 4.1.0 | MIT | macOS |
| [objc2-foundation](https://crates.io/crates/objc2-foundation/0.2.2) | 0.2.2 | MIT | macOS |
| [objc2-foundation](https://crates.io/crates/objc2-foundation/0.3.2) | 0.3.2 | MIT | macOS |
| [objc2-io-surface](https://crates.io/crates/objc2-io-surface/0.3.2) | 0.3.2 | Zlib OR Apache-2.0 OR MIT | macOS |
| [objc2-metal](https://crates.io/crates/objc2-metal/0.2.2) | 0.2.2 | MIT | macOS |
| [objc2-metal](https://crates.io/crates/objc2-metal/0.3.2) | 0.3.2 | Zlib OR Apache-2.0 OR MIT | macOS |
| [objc2-quartz-core](https://crates.io/crates/objc2-quartz-core/0.2.2) | 0.2.2 | MIT | macOS |
| [objc2-quartz-core](https://crates.io/crates/objc2-quartz-core/0.3.2) | 0.3.2 | Zlib OR Apache-2.0 OR MIT | macOS |
| [objc2-uniform-type-identifiers](https://crates.io/crates/objc2-uniform-type-identifiers/0.3.2) | 0.3.2 | Zlib OR Apache-2.0 OR MIT | macOS |
| [once_cell](https://crates.io/crates/once_cell/1.21.4) | 1.21.4 | MIT OR Apache-2.0 | all |
| [once_cell_polyfill](https://crates.io/crates/once_cell_polyfill/1.70.2) | 1.70.2 | MIT OR Apache-2.0 | Windows |
| [option-ext](https://crates.io/crates/option-ext/0.2.0) | 0.2.0 | MPL-2.0 | macOS, Linux, Windows |
| [ordered-float](https://crates.io/crates/ordered-float/5.5.0) | 5.5.0 | MIT | all |
| [ordered-stream](https://crates.io/crates/ordered-stream/0.2.0) | 0.2.0 | MIT OR Apache-2.0 | Linux |
| [ordermap](https://crates.io/crates/ordermap/1.2.2) | 1.2.2 | Apache-2.0 OR MIT | all |
| [os_pipe](https://crates.io/crates/os_pipe/1.2.3) | 1.2.3 | MIT | Linux |
| [owned_ttf_parser](https://crates.io/crates/owned_ttf_parser/0.25.3) | 0.25.3 | Apache-2.0 | Linux |
| [oxc_index](https://crates.io/crates/oxc_index/5.0.1) | 5.0.1 | MIT | all |
| [parking](https://crates.io/crates/parking/2.2.1) | 2.2.1 | Apache-2.0 OR MIT | Linux |
| [parking_lot](https://crates.io/crates/parking_lot/0.12.5) | 0.12.5 | MIT OR Apache-2.0 | all |
| [parking_lot](https://crates.io/crates/parking_lot/0.13.0) | 0.13.0 | MIT OR Apache-2.0 | all |
| [parking_lot_core](https://crates.io/crates/parking_lot_core/0.10.0) | 0.10.0 | MIT OR Apache-2.0 | all |
| [parking_lot_core](https://crates.io/crates/parking_lot_core/0.9.12) | 0.9.12 | MIT OR Apache-2.0 | all |
| [parlance](https://crates.io/crates/parlance/0.1.1) | 0.1.1 | Apache-2.0 OR MIT | all |
| [path-slash](https://crates.io/crates/path-slash/0.2.1) | 0.2.1 | MIT | all |
| [pathdiff](https://crates.io/crates/pathdiff/0.2.3) | 0.2.3 | MIT OR Apache-2.0 | all |
| [peniko](https://crates.io/crates/peniko/0.6.1) | 0.6.1 | Apache-2.0 OR MIT | all |
| [percent-encoding](https://crates.io/crates/percent-encoding/2.3.2) | 2.3.2 | MIT OR Apache-2.0 | all |
| [petgraph](https://crates.io/crates/petgraph/0.8.3) | 0.8.3 | MIT OR Apache-2.0 | Linux |
| [phf](https://crates.io/crates/phf/0.14.0) | 0.14.0 | MIT | Linux |
| [phf_generator](https://crates.io/crates/phf_generator/0.14.0) | 0.14.0 | MIT | Linux |
| [phf_macros](https://crates.io/crates/phf_macros/0.14.0) | 0.14.0 | MIT | Linux |
| [phf_shared](https://crates.io/crates/phf_shared/0.14.0) | 0.14.0 | MIT | Linux |
| [pin-project](https://crates.io/crates/pin-project/1.1.13) | 1.1.13 | Apache-2.0 OR MIT | the web |
| [pin-project-internal](https://crates.io/crates/pin-project-internal/1.1.13) | 1.1.13 | Apache-2.0 OR MIT | the web |
| [pin-project-lite](https://crates.io/crates/pin-project-lite/0.2.19) | 0.2.19 | Apache-2.0 OR MIT | all |
| [piper](https://crates.io/crates/piper/0.2.5) | 0.2.5 | MIT OR Apache-2.0 | Linux |
| [png](https://crates.io/crates/png/0.18.1) | 0.18.1 | MIT OR Apache-2.0 | all |
| [poll-promise](https://crates.io/crates/poll-promise/0.3.0) | 0.3.0 | MIT OR Apache-2.0 | macOS, Linux, Windows |
| [polling](https://crates.io/crates/polling/3.11.0) | 3.11.0 | Apache-2.0 OR MIT | Linux |
| [pollster](https://crates.io/crates/pollster/0.4.0) | 0.4.0 | Apache-2.0 OR MIT | Linux |
| [pollster](https://crates.io/crates/pollster/1.0.1) | 1.0.1 | Apache-2.0 OR MIT | macOS, Linux, Windows |
| [polycool](https://crates.io/crates/polycool/0.4.0) | 0.4.0 | MIT OR Apache-2.0 | all |
| [portable-atomic](https://crates.io/crates/portable-atomic/1.15.0) | 1.15.0 | Apache-2.0 OR MIT | all |
| [postcard](https://crates.io/crates/postcard/1.1.3) | 1.1.3 | MIT OR Apache-2.0 | all |
| [potential_utf](https://crates.io/crates/potential_utf/0.1.6) | 0.1.6 | Unicode-3.0 | all |
| [presser](https://crates.io/crates/presser/0.3.1) | 0.3.1 | MIT OR Apache-2.0 | macOS, Linux, Windows |
| [proc-macro-crate](https://crates.io/crates/proc-macro-crate/3.5.0) | 3.5.0 | MIT OR Apache-2.0 | all |
| [proc-macro-utils](https://crates.io/crates/proc-macro-utils/0.10.0) | 0.10.0 | MIT OR Apache-2.0 | all |
| [proc-macro2](https://crates.io/crates/proc-macro2/1.0.107) | 1.0.107 | MIT OR Apache-2.0 | all |
| [profiling](https://crates.io/crates/profiling/1.0.18) | 1.0.18 | MIT OR Apache-2.0 | all |
| [pxfm](https://crates.io/crates/pxfm/0.1.30) | 0.1.30 | BSD-3-Clause OR Apache-2.0 | all |
| [quick-error](https://crates.io/crates/quick-error/2.0.1) | 2.0.1 | MIT OR Apache-2.0 | all |
| [quick-xml](https://crates.io/crates/quick-xml/0.41.0) | 0.41.0 | MIT | all |
| [quote](https://crates.io/crates/quote/1.0.47) | 1.0.47 | MIT OR Apache-2.0 | all |
| [quote-use](https://crates.io/crates/quote-use/0.8.4) | 0.8.4 | MIT | all |
| [quote-use-macros](https://crates.io/crates/quote-use-macros/0.8.4) | 0.8.4 | MIT | all |
| [raffia](https://crates.io/crates/raffia/0.13.0) | 0.13.0 | MIT | all |
| [raffia_macro](https://crates.io/crates/raffia_macro/0.2.1) | 0.2.1 | MIT | all |
| [rand](https://crates.io/crates/rand/0.10.5) | 0.10.5 | MIT OR Apache-2.0 | all |
| [rand_core](https://crates.io/crates/rand_core/0.10.1) | 0.10.1 | MIT OR Apache-2.0 | all |
| [range-alloc](https://crates.io/crates/range-alloc/0.1.5) | 0.1.5 | MIT OR Apache-2.0 | Windows |
| [raw-window-handle](https://crates.io/crates/raw-window-handle/0.6.2) | 0.6.2 | MIT OR Apache-2.0 OR Zlib | all |
| [raw-window-metal](https://crates.io/crates/raw-window-metal/1.1.0) | 1.1.0 | MIT OR Apache-2.0 | macOS |
| [read-fonts](https://crates.io/crates/read-fonts/0.41.0) | 0.41.0 | MIT OR Apache-2.0 | all |
| [regex](https://crates.io/crates/regex/1.13.1) | 1.13.1 | MIT OR Apache-2.0 | all |
| [regex-automata](https://crates.io/crates/regex-automata/0.4.18) | 0.4.18 | MIT OR Apache-2.0 | all |
| [regex-syntax](https://crates.io/crates/regex-syntax/0.8.11) | 0.8.11 | MIT OR Apache-2.0 | all |
| [renderdoc-sys](https://crates.io/crates/renderdoc-sys/1.1.0) | 1.1.0 | MIT OR Apache-2.0 | macOS, Linux, Windows |
| [rfd](https://crates.io/crates/rfd/0.17.2) | 0.17.2 | MIT | macOS, Linux, Windows |
| [ropey](https://crates.io/crates/ropey/1.6.1) | 1.6.1 | MIT | all |
| [ruff_annotate_snippets](https://crates.io/crates/ruff_annotate_snippets/0.0.9) | 0.0.9 | MIT OR Apache-2.0 | all |
| [ruff_cache](https://crates.io/crates/ruff_cache/0.0.9) | 0.0.9 | MIT | all |
| [ruff_db](https://crates.io/crates/ruff_db/0.0.9) | 0.0.9 | MIT | all |
| [ruff_diagnostics](https://crates.io/crates/ruff_diagnostics/0.0.9) | 0.0.9 | MIT | all |
| [ruff_formatter](https://crates.io/crates/ruff_formatter/0.0.9) | 0.0.9 | MIT | all |
| [ruff_macros](https://crates.io/crates/ruff_macros/0.0.9) | 0.0.9 | MIT | all |
| [ruff_memory_usage](https://crates.io/crates/ruff_memory_usage/0.0.9) | 0.0.9 | MIT | all |
| [ruff_notebook](https://crates.io/crates/ruff_notebook/0.0.9) | 0.0.9 | MIT | all |
| [ruff_python_ast](https://crates.io/crates/ruff_python_ast/0.0.9) | 0.0.9 | MIT | all |
| [ruff_python_formatter](https://crates.io/crates/ruff_python_formatter/0.0.9) | 0.0.9 | MIT | all |
| [ruff_python_parser](https://crates.io/crates/ruff_python_parser/0.0.9) | 0.0.9 | MIT | all |
| [ruff_python_trivia](https://crates.io/crates/ruff_python_trivia/0.0.9) | 0.0.9 | MIT | all |
| [ruff_source_file](https://crates.io/crates/ruff_source_file/0.0.9) | 0.0.9 | MIT | all |
| [ruff_text_size](https://crates.io/crates/ruff_text_size/0.0.9) | 0.0.9 | MIT | all |
| [rustc-hash](https://crates.io/crates/rustc-hash/1.1.0) | 1.1.0 | Apache-2.0 OR MIT | all |
| [rustc-hash](https://crates.io/crates/rustc-hash/2.1.3) | 2.1.3 | Apache-2.0 OR MIT | all |
| [rustix](https://crates.io/crates/rustix/0.38.44) | 0.38.44 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | Linux |
| [rustix](https://crates.io/crates/rustix/1.1.6) | 1.1.6 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | macOS, Linux |
| [rustversion](https://crates.io/crates/rustversion/1.0.23) | 1.0.23 | MIT OR Apache-2.0 | all |
| [ryu](https://crates.io/crates/ryu/1.0.23) | 1.0.23 | Apache-2.0 OR BSL-1.0 | all |
| [salsa](https://crates.io/crates/salsa/0.28.7) | 0.28.7 | Apache-2.0 OR MIT | all |
| [salsa-macro-rules](https://crates.io/crates/salsa-macro-rules/0.28.7) | 0.28.7 | Apache-2.0 OR MIT | all |
| [salsa-macros](https://crates.io/crates/salsa-macros/0.28.7) | 0.28.7 | Apache-2.0 OR MIT | all |
| [same-file](https://crates.io/crates/same-file/1.0.6) | 1.0.6 | Unlicense OR MIT | all |
| [scoped-tls](https://crates.io/crates/scoped-tls/1.0.1) | 1.0.1 | MIT OR Apache-2.0 | Linux |
| [scopeguard](https://crates.io/crates/scopeguard/1.2.0) | 1.2.0 | MIT OR Apache-2.0 | all |
| [sctk-adwaita](https://crates.io/crates/sctk-adwaita/0.10.1) | 0.10.1 | MIT | Linux |
| [seahash](https://crates.io/crates/seahash/4.1.0) | 4.1.0 | MIT | all |
| [self_cell](https://crates.io/crates/self_cell/1.3.0) | 1.3.0 | Apache-2.0 OR GPL-2.0-only | all |
| [send_wrapper](https://crates.io/crates/send_wrapper/0.6.0) | 0.6.0 | MIT OR Apache-2.0 | the web |
| [serde](https://crates.io/crates/serde/1.0.230) | 1.0.230 | MIT OR Apache-2.0 | all |
| [serde_core](https://crates.io/crates/serde_core/1.0.230) | 1.0.230 | MIT OR Apache-2.0 | all |
| [serde_derive](https://crates.io/crates/serde_derive/1.0.230) | 1.0.230 | MIT OR Apache-2.0 | all |
| [serde_json](https://crates.io/crates/serde_json/1.0.157) | 1.0.157 | MIT OR Apache-2.0 | all |
| [serde_repr](https://crates.io/crates/serde_repr/0.1.21) | 0.1.21 | MIT OR Apache-2.0 | Linux |
| [serde_spanned](https://crates.io/crates/serde_spanned/1.1.3) | 1.1.3 | MIT OR Apache-2.0 | all |
| [sha2](https://crates.io/crates/sha2/0.10.9) | 0.10.9 | MIT OR Apache-2.0 | all |
| [signal-hook-registry](https://crates.io/crates/signal-hook-registry/1.4.8) | 1.4.8 | MIT OR Apache-2.0 | Linux |
| [simd-adler32](https://crates.io/crates/simd-adler32/0.3.10) | 0.3.10 | MIT | all |
| [simdutf8](https://crates.io/crates/simdutf8/0.1.5) | 0.1.5 | MIT OR Apache-2.0 | macOS, Linux, Windows |
| [similar](https://crates.io/crates/similar/2.7.0) | 2.7.0 | Apache-2.0 | all |
| [similar](https://crates.io/crates/similar/3.3.0) | 3.3.0 | Apache-2.0 | all |
| [siphasher](https://crates.io/crates/siphasher/1.0.4) | 1.0.4 | MIT OR Apache-2.0 | Linux |
| [skrifa](https://crates.io/crates/skrifa/0.44.0) | 0.44.0 | MIT OR Apache-2.0 | all |
| [slab](https://crates.io/crates/slab/0.4.12) | 0.4.12 | MIT | Linux, the web |
| [slotmap](https://crates.io/crates/slotmap/1.1.1) | 1.1.1 | Zlib | the web |
| [smallvec](https://crates.io/crates/smallvec/1.16.2) | 1.16.2 | MIT OR Apache-2.0 | all |
| [smithay-client-toolkit](https://crates.io/crates/smithay-client-toolkit/0.19.2) | 0.19.2 | MIT | Linux |
| [smithay-client-toolkit](https://crates.io/crates/smithay-client-toolkit/0.20.0) | 0.20.0 | MIT | Linux |
| [smithay-clipboard](https://crates.io/crates/smithay-clipboard/0.7.3) | 0.7.3 | MIT | Linux |
| [smol_str](https://crates.io/crates/smol_str/0.2.2) | 0.2.2 | MIT OR Apache-2.0 | all |
| [spirv](https://crates.io/crates/spirv/0.4.0+sdk-1.4.341.0) | 0.4.0+sdk-1.4.341.0 | Apache-2.0 | all |
| [stable_deref_trait](https://crates.io/crates/stable_deref_trait/1.2.1) | 1.2.1 | MIT OR Apache-2.0 | all |
| [static_assertions](https://crates.io/crates/static_assertions/1.1.0) | 1.1.0 | MIT OR Apache-2.0 | all |
| [str_indices](https://crates.io/crates/str_indices/0.4.4) | 0.4.4 | MIT OR Apache-2.0 | all |
| [strict-num](https://crates.io/crates/strict-num/0.1.1) | 0.1.1 | MIT | Linux |
| [strsim](https://crates.io/crates/strsim/0.11.1) | 0.11.1 | MIT | all |
| [supports-hyperlinks](https://crates.io/crates/supports-hyperlinks/3.2.0) | 3.2.0 | Apache-2.0 | all |
| [swc_next_allocator](https://crates.io/crates/swc_next_allocator/0.6.1) | 0.6.1 | Apache-2.0 | all |
| [swc_next_ast_macros](https://crates.io/crates/swc_next_ast_macros/0.6.1) | 0.6.1 | Apache-2.0 | all |
| [swc_next_ecma_ast](https://crates.io/crates/swc_next_ecma_ast/0.6.1) | 0.6.1 | Apache-2.0 | all |
| [swc_next_ecma_formatter](https://crates.io/crates/swc_next_ecma_formatter/0.6.1) | 0.6.1 | Apache-2.0 | all |
| [swc_next_ecma_parser](https://crates.io/crates/swc_next_ecma_parser/0.6.1) | 0.6.1 | Apache-2.0 | all |
| [swc_next_formatter_core](https://crates.io/crates/swc_next_formatter_core/0.6.1) | 0.6.1 | Apache-2.0 | all |
| [swc_next_simd](https://crates.io/crates/swc_next_simd/0.6.1) | 0.6.1 | Apache-2.0 | all |
| [syn](https://crates.io/crates/syn/2.0.119) | 2.0.119 | MIT OR Apache-2.0 | all |
| [syn](https://crates.io/crates/syn/3.0.10) | 3.0.10 | MIT OR Apache-2.0 | all |
| [synstructure](https://crates.io/crates/synstructure/0.14.0) | 0.14.0 | MIT | all |
| [sys-locale](https://crates.io/crates/sys-locale/0.3.2) | 0.3.2 | MIT OR Apache-2.0 | all |
| [termcolor](https://crates.io/crates/termcolor/1.4.1) | 1.4.1 | Unlicense OR MIT | all |
| [thin-vec](https://crates.io/crates/thin-vec/0.2.21) | 0.2.21 | MIT OR Apache-2.0 | all |
| [thiserror](https://crates.io/crates/thiserror/1.0.69) | 1.0.69 | MIT OR Apache-2.0 | Linux |
| [thiserror](https://crates.io/crates/thiserror/2.0.21) | 2.0.21 | MIT OR Apache-2.0 | all |
| [thiserror-impl](https://crates.io/crates/thiserror-impl/1.0.69) | 1.0.69 | MIT OR Apache-2.0 | Linux |
| [thiserror-impl](https://crates.io/crates/thiserror-impl/2.0.21) | 2.0.21 | MIT OR Apache-2.0 | all |
| [tiff](https://crates.io/crates/tiff/0.11.3) | 0.11.3 | MIT | all |
| [tiny-skia](https://crates.io/crates/tiny-skia/0.11.4) | 0.11.4 | BSD-3-Clause | Linux |
| [tiny-skia-path](https://crates.io/crates/tiny-skia-path/0.11.4) | 0.11.4 | BSD-3-Clause | Linux |
| [tiny_pretty](https://crates.io/crates/tiny_pretty/0.4.5) | 0.4.5 | MIT | all |
| [tinystr](https://crates.io/crates/tinystr/0.8.4) | 0.8.4 | Unicode-3.0 | all |
| [tinyvec](https://crates.io/crates/tinyvec/1.13.3) | 1.13.3 | Zlib OR Apache-2.0 OR MIT | all |
| [toml](https://crates.io/crates/toml/1.1.8+spec-1.1.0) | 1.1.8+spec-1.1.0 | MIT OR Apache-2.0 | all |
| [toml_datetime](https://crates.io/crates/toml_datetime/1.1.3+spec-1.1.0) | 1.1.3+spec-1.1.0 | MIT OR Apache-2.0 | all |
| [toml_edit](https://crates.io/crates/toml_edit/0.25.15+spec-1.1.0) | 0.25.15+spec-1.1.0 | MIT OR Apache-2.0 | all |
| [toml_parser](https://crates.io/crates/toml_parser/1.1.7+spec-1.1.0) | 1.1.7+spec-1.1.0 | MIT OR Apache-2.0 | all |
| [toml_writer](https://crates.io/crates/toml_writer/1.2.0+spec-1.1.0) | 1.2.0+spec-1.1.0 | MIT OR Apache-2.0 | all |
| [tracing](https://crates.io/crates/tracing/0.1.44) | 0.1.44 | MIT | all |
| [tracing-attributes](https://crates.io/crates/tracing-attributes/0.1.31) | 0.1.31 | MIT | all |
| [tracing-core](https://crates.io/crates/tracing-core/0.1.36) | 0.1.36 | MIT | all |
| [tree_magic_mini](https://crates.io/crates/tree_magic_mini/3.2.2) | 3.2.2 | MIT | Linux |
| [ttf-parser](https://crates.io/crates/ttf-parser/0.25.1) | 0.25.1 | MIT OR Apache-2.0 | Linux |
| [ty_static](https://crates.io/crates/ty_static/0.0.9) | 0.0.9 | MIT | all |
| [type-map](https://crates.io/crates/type-map/0.5.1) | 0.5.1 | MIT OR Apache-2.0 | all |
| [typed-path](https://crates.io/crates/typed-path/0.12.4) | 0.12.4 | MIT OR Apache-2.0 | all |
| [typenum](https://crates.io/crates/typenum/1.20.1) | 1.20.1 | MIT OR Apache-2.0 | all |
| [unicode-bidi](https://crates.io/crates/unicode-bidi/0.3.18) | 0.3.18 | MIT OR Apache-2.0 | all |
| [unicode-general-category](https://crates.io/crates/unicode-general-category/1.1.0) | 1.1.0 | Apache-2.0 | all |
| [unicode-id-start](https://crates.io/crates/unicode-id-start/1.5.0) | 1.5.0 | (MIT OR Apache-2.0) AND Unicode-3.0 | all |
| [unicode-ident](https://crates.io/crates/unicode-ident/1.0.26) | 1.0.26 | (MIT OR Apache-2.0) AND Unicode-3.0 | all |
| [unicode-normalization](https://crates.io/crates/unicode-normalization/0.1.26) | 0.1.26 | (MIT OR Apache-2.0) AND Unicode-3.0 | all |
| [unicode-properties](https://crates.io/crates/unicode-properties/0.1.4) | 0.1.4 | MIT OR Apache-2.0 | all |
| [unicode-script](https://crates.io/crates/unicode-script/0.5.9) | 0.5.9 | MIT OR Apache-2.0 | macOS, Linux, Windows |
| [unicode-segmentation](https://crates.io/crates/unicode-segmentation/1.13.3) | 1.13.3 | MIT OR Apache-2.0 | all |
| [unicode-width](https://crates.io/crates/unicode-width/0.2.2) | 0.2.2 | MIT OR Apache-2.0 | all |
| [url](https://crates.io/crates/url/2.5.9) | 2.5.9 | MIT OR Apache-2.0 | macOS, Linux, Windows |
| [utf16_iter](https://crates.io/crates/utf16_iter/1.0.5) | 1.0.5 | Apache-2.0 OR MIT | all |
| [utf8_iter](https://crates.io/crates/utf8_iter/1.0.4) | 1.0.4 | Apache-2.0 OR MIT | all |
| [utf8parse](https://crates.io/crates/utf8parse/0.2.2) | 0.2.2 | Apache-2.0 OR MIT | all |
| [uuid](https://crates.io/crates/uuid/1.27.0) | 1.27.0 | Apache-2.0 OR MIT | all |
| [vello_common](https://crates.io/crates/vello_common/0.2.0) | 0.2.0 | Apache-2.0 OR MIT | all |
| [vello_cpu](https://crates.io/crates/vello_cpu/0.2.0) | 0.2.0 | Apache-2.0 OR MIT | all |
| [walkdir](https://crates.io/crates/walkdir/2.5.0) | 2.5.0 | Unlicense OR MIT | all |
| [wasm-bindgen](https://crates.io/crates/wasm-bindgen/0.2.129) | 0.2.129 | MIT OR Apache-2.0 | the web |
| [wasm-bindgen-futures](https://crates.io/crates/wasm-bindgen-futures/0.4.79) | 0.4.79 | MIT OR Apache-2.0 | the web |
| [wasm-bindgen-macro](https://crates.io/crates/wasm-bindgen-macro/0.2.129) | 0.2.129 | MIT OR Apache-2.0 | the web |
| [wasm-bindgen-macro-support](https://crates.io/crates/wasm-bindgen-macro-support/0.2.129) | 0.2.129 | MIT OR Apache-2.0 | the web |
| [wasm-bindgen-shared](https://crates.io/crates/wasm-bindgen-shared/0.2.129) | 0.2.129 | MIT OR Apache-2.0 | the web |
| [wayland-backend](https://crates.io/crates/wayland-backend/0.3.17) | 0.3.17 | MIT | Linux |
| [wayland-client](https://crates.io/crates/wayland-client/0.31.15) | 0.31.15 | MIT | Linux |
| [wayland-csd-frame](https://crates.io/crates/wayland-csd-frame/0.3.0) | 0.3.0 | MIT | Linux |
| [wayland-cursor](https://crates.io/crates/wayland-cursor/0.31.14) | 0.31.14 | MIT | Linux |
| [wayland-protocols](https://crates.io/crates/wayland-protocols/0.32.13) | 0.32.13 | MIT | Linux |
| [wayland-protocols-experimental](https://crates.io/crates/wayland-protocols-experimental/20250721.0.1) | 20250721.0.1 | MIT | Linux |
| [wayland-protocols-misc](https://crates.io/crates/wayland-protocols-misc/0.3.12) | 0.3.12 | MIT | Linux |
| [wayland-protocols-wlr](https://crates.io/crates/wayland-protocols-wlr/0.3.12) | 0.3.12 | MIT | Linux |
| [wayland-scanner](https://crates.io/crates/wayland-scanner/0.31.11) | 0.31.11 | MIT | Linux |
| [wayland-sys](https://crates.io/crates/wayland-sys/0.31.11) | 0.31.11 | MIT | macOS, Linux |
| [web-sys](https://crates.io/crates/web-sys/0.3.106) | 0.3.106 | MIT OR Apache-2.0 | the web |
| [web-time](https://crates.io/crates/web-time/1.1.0) | 1.1.0 | MIT OR Apache-2.0 | all |
| [webbrowser](https://crates.io/crates/webbrowser/1.2.6) | 1.2.6 | MIT OR Apache-2.0 | macOS, Linux, Windows |
| [weezl](https://crates.io/crates/weezl/0.1.12) | 0.1.12 | MIT OR Apache-2.0 | all |
| [wgpu](https://crates.io/crates/wgpu/30.0.1) | 30.0.1 | MIT OR Apache-2.0 | all |
| [wgpu-core](https://crates.io/crates/wgpu-core/30.0.1) | 30.0.1 | MIT OR Apache-2.0 | all |
| [wgpu-core-deps-apple](https://crates.io/crates/wgpu-core-deps-apple/30.0.1) | 30.0.1 | MIT OR Apache-2.0 | macOS |
| [wgpu-core-deps-wasm](https://crates.io/crates/wgpu-core-deps-wasm/30.0.1) | 30.0.1 | MIT OR Apache-2.0 | the web |
| [wgpu-core-deps-windows-linux-android](https://crates.io/crates/wgpu-core-deps-windows-linux-android/30.0.1) | 30.0.1 | MIT OR Apache-2.0 | Linux, Windows |
| [wgpu-hal](https://crates.io/crates/wgpu-hal/30.0.1) | 30.0.1 | MIT OR Apache-2.0 | all |
| [wgpu-naga-bridge](https://crates.io/crates/wgpu-naga-bridge/30.0.1) | 30.0.1 | MIT OR Apache-2.0 | all |
| [wgpu-types](https://crates.io/crates/wgpu-types/30.0.1) | 30.0.1 | MIT OR Apache-2.0 | all |
| [winapi-util](https://crates.io/crates/winapi-util/0.1.11) | 0.1.11 | Unlicense OR MIT | Windows |
| [windows](https://crates.io/crates/windows/0.62.2) | 0.62.2 | MIT OR Apache-2.0 | Windows |
| [windows-collections](https://crates.io/crates/windows-collections/0.3.2) | 0.3.2 | MIT OR Apache-2.0 | Windows |
| [windows-core](https://crates.io/crates/windows-core/0.62.2) | 0.62.2 | MIT OR Apache-2.0 | Windows |
| [windows-future](https://crates.io/crates/windows-future/0.3.2) | 0.3.2 | MIT OR Apache-2.0 | Windows |
| [windows-implement](https://crates.io/crates/windows-implement/0.60.2) | 0.60.2 | MIT OR Apache-2.0 | Windows |
| [windows-interface](https://crates.io/crates/windows-interface/0.59.3) | 0.59.3 | MIT OR Apache-2.0 | Windows |
| [windows-link](https://crates.io/crates/windows-link/0.2.1) | 0.2.1 | MIT OR Apache-2.0 | Windows |
| [windows-numerics](https://crates.io/crates/windows-numerics/0.3.1) | 0.3.1 | MIT OR Apache-2.0 | Windows |
| [windows-registry](https://crates.io/crates/windows-registry/0.6.1) | 0.6.1 | MIT OR Apache-2.0 | Windows |
| [windows-result](https://crates.io/crates/windows-result/0.4.1) | 0.4.1 | MIT OR Apache-2.0 | Windows |
| [windows-strings](https://crates.io/crates/windows-strings/0.5.1) | 0.5.1 | MIT OR Apache-2.0 | Windows |
| [windows-sys](https://crates.io/crates/windows-sys/0.52.0) | 0.52.0 | MIT OR Apache-2.0 | Windows |
| [windows-sys](https://crates.io/crates/windows-sys/0.59.0) | 0.59.0 | MIT OR Apache-2.0 | Windows |
| [windows-sys](https://crates.io/crates/windows-sys/0.61.2) | 0.61.2 | MIT OR Apache-2.0 | Windows |
| [windows-targets](https://crates.io/crates/windows-targets/0.52.6) | 0.52.6 | MIT OR Apache-2.0 | Windows |
| [windows-threading](https://crates.io/crates/windows-threading/0.2.1) | 0.2.1 | MIT OR Apache-2.0 | Windows |
| [windows_x86_64_gnu](https://crates.io/crates/windows_x86_64_gnu/0.52.6) | 0.52.6 | MIT OR Apache-2.0 | Windows |
| [winnow](https://crates.io/crates/winnow/1.0.4) | 1.0.4 | MIT | all |
| [winsafe](https://crates.io/crates/winsafe/0.0.29) | 0.0.29 | MIT | Windows |
| [wl-clipboard-rs](https://crates.io/crates/wl-clipboard-rs/0.9.4) | 0.9.4 | MIT OR Apache-2.0 | Linux |
| [write16](https://crates.io/crates/write16/1.0.0) | 1.0.0 | Apache-2.0 OR MIT | all |
| [writeable](https://crates.io/crates/writeable/0.6.4) | 0.6.4 | Unicode-3.0 | all |
| [x11-dl](https://crates.io/crates/x11-dl/2.21.0) | 2.21.0 | MIT | Linux |
| [x11rb](https://crates.io/crates/x11rb/0.13.2) | 0.13.2 | MIT OR Apache-2.0 | Linux |
| [x11rb-protocol](https://crates.io/crates/x11rb-protocol/0.13.2) | 0.13.2 | MIT OR Apache-2.0 | Linux |
| [xcursor](https://crates.io/crates/xcursor/0.3.11) | 0.3.11 | MIT | Linux |
| [xkbcommon-dl](https://crates.io/crates/xkbcommon-dl/0.4.2) | 0.4.2 | MIT | Linux |
| [xkeysym](https://crates.io/crates/xkeysym/0.2.1) | 0.2.1 | MIT OR Apache-2.0 OR Zlib | Linux |
| [xxhash-rust](https://crates.io/crates/xxhash-rust/0.8.21) | 0.8.21 | BSL-1.0 | macOS, Linux, Windows |
| [yeslogic-fontconfig-sys](https://crates.io/crates/yeslogic-fontconfig-sys/6.0.2) | 6.0.2 | MIT | Linux |
| [yoke](https://crates.io/crates/yoke/0.8.4) | 0.8.4 | Unicode-3.0 | all |
| [yoke-derive](https://crates.io/crates/yoke-derive/0.8.4) | 0.8.4 | Unicode-3.0 | all |
| [zbus](https://crates.io/crates/zbus/5.19.0) | 5.19.0 | MIT | Linux |
| [zbus-lockstep](https://crates.io/crates/zbus-lockstep/0.5.2) | 0.5.2 | MIT | Linux |
| [zbus-lockstep-macros](https://crates.io/crates/zbus-lockstep-macros/0.5.2) | 0.5.2 | MIT | Linux |
| [zbus_macros](https://crates.io/crates/zbus_macros/5.19.0) | 5.19.0 | MIT | Linux |
| [zbus_names](https://crates.io/crates/zbus_names/4.3.4) | 4.3.4 | MIT | Linux |
| [zbus_xml](https://crates.io/crates/zbus_xml/5.2.1) | 5.2.1 | MIT | Linux |
| [zcheapstr](https://crates.io/crates/zcheapstr/1.1.0) | 1.1.0 | MIT | Linux |
| [zerocopy](https://crates.io/crates/zerocopy/0.8.61) | 0.8.61 | BSD-2-Clause OR Apache-2.0 OR MIT | all |
| [zerocopy-derive](https://crates.io/crates/zerocopy-derive/0.8.61) | 0.8.61 | BSD-2-Clause OR Apache-2.0 OR MIT | all |
| [zerofrom](https://crates.io/crates/zerofrom/0.1.8) | 0.1.8 | Unicode-3.0 | all |
| [zerofrom-derive](https://crates.io/crates/zerofrom-derive/0.1.8) | 0.1.8 | Unicode-3.0 | all |
| [zerotrie](https://crates.io/crates/zerotrie/0.2.5) | 0.2.5 | Unicode-3.0 | all |
| [zerovec](https://crates.io/crates/zerovec/0.11.9) | 0.11.9 | Unicode-3.0 | all |
| [zerovec-derive](https://crates.io/crates/zerovec-derive/0.11.7) | 0.11.7 | Unicode-3.0 | all |
| [zip](https://crates.io/crates/zip/8.6.0) | 8.6.0 | MIT | all |
| [zlib-rs](https://crates.io/crates/zlib-rs/0.6.8) | 0.6.8 | Zlib | all |
| [zmij](https://crates.io/crates/zmij/1.0.23) | 1.0.23 | MIT | all |
| [zmij_ecma](https://crates.io/crates/zmij_ecma/1.0.23) | 1.0.23 | MIT | all |
| [zune-core](https://crates.io/crates/zune-core/0.5.3) | 0.5.3 | MIT OR Apache-2.0 OR Zlib | all |
| [zune-jpeg](https://crates.io/crates/zune-jpeg/0.5.15) | 0.5.15 | MIT OR Apache-2.0 OR Zlib | all |
| [zvariant](https://crates.io/crates/zvariant/5.15.0) | 5.15.0 | MIT | Linux |
| [zvariant_derive](https://crates.io/crates/zvariant_derive/5.15.0) | 5.15.0 | MIT | Linux |
| [zvariant_utils](https://crates.io/crates/zvariant_utils/4.2.0) | 4.2.0 | MIT | Linux |

<!-- end of packages -->

Programs made with the GNU compiler for Windows, as `docker/build.sh windows` makes them, also contain parts of the
runtime of mingw-w64 and of libgcc. The notices of the first are in `mingw-w64.txt` beside OTHERS.txt; the GCC Runtime
Library Exception allows the second in programs under any licence.

## Licence texts

Every build carries the texts of all these licences, with the names of the people who hold the rights, in the file
OTHERS.txt. `packaging/licences.py TARGET` prints it. For packages that come without a licence file it takes
those of their repositories from [packaging/licence-texts](packaging/licence-texts/README.md).
