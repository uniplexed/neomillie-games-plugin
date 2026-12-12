# Third-party notices

NeoMillie Games is GPL-3.0-or-later. What it uses, and where it comes from.

## Code adapted from other projects

- The idea of writing a file as `NAME.part`, claiming its space, syncing it and reading it back before it is renamed,
  and of finishing a run that was cut from a journal (`src/compress.rs`), is adapted from `tools/pocket-plugin` of
  openfpga-PlayStation by GuardianSoul, under the MIT licence:

  MIT License

  Copyright (c) 2026 GuardianSoul

  Permission is hereby granted, free of charge, to any person obtaining a copy
  of this software and associated documentation files (the "Software"), to deal
  in the Software without restriction, including without limitation the rights
  to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
  copies of the Software, and to permit persons to whom the Software is
  furnished to do so, subject to the following conditions:

  The above copyright notice and this permission notice shall be included in all
  copies or substantial portions of the Software.

  THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
  IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
  FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
  AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
  LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
  OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
  SOFTWARE.

- The `.mlz` layout, the settings and the names follow `tools/cartconv` of the NeoMillie repository
  (GPL-3.0-or-later); the tests compare this plugin with it, and it is not part of what is built. `src/games.rs` is
  generated from its game list.
- The per-game settings for a game that is not in the list follow the table `neo_quirks` of MiSTer's
  `neogeo_loader.cpp` (Main_MiSTer, GPL).

## Crates

Each is used under the licence shown (where it offers a choice, the permissive one). The build downloads them; none is
copied into this repository. `lzma-rust2` is the LZMA encoder and decoder of the `.mlz` file, `flate2` reads zip
entries.

| Crate | Version | Licence |
|---|---|---|
| adler2 | 2.0.1 | 0BSD OR MIT OR Apache-2.0 |
| anyhow | 1.0.105 | MIT OR Apache-2.0 |
| base64 | 0.22.1 | MIT OR Apache-2.0 |
| bytemuck | 1.25.2 | Zlib OR Apache-2.0 OR MIT |
| bytes | 1.12.2 | MIT |
| cfg-if | 1.0.5 | MIT OR Apache-2.0 |
| crc32fast | 1.5.6 | MIT OR Apache-2.0 |
| either | 1.19.0 | MIT OR Apache-2.0 |
| equivalent | 1.0.3 | Apache-2.0 OR MIT |
| extism-convert | 1.42.0 | BSD-3-Clause |
| extism-convert-macros | 1.42.0 | BSD-3-Clause |
| extism-manifest | 1.42.0 | BSD-3-Clause |
| extism-pdk | 1.4.1 | BSD-3-Clause |
| extism-pdk-derive | 1.4.1 | BSD-3-Clause |
| flate2 | 1.1.11 | MIT OR Apache-2.0 |
| hashbrown | 0.17.2 | MIT OR Apache-2.0 |
| indexmap | 2.14.2 | Apache-2.0 OR MIT |
| itertools | 0.15.0 | MIT OR Apache-2.0 |
| itoa | 1.0.19 | MIT OR Apache-2.0 |
| lzma-rust2 | 0.26.1 | Apache-2.0 |
| manyhow | 0.11.4 | MIT OR Apache-2.0 |
| manyhow-macros | 0.11.4 | MIT OR Apache-2.0 |
| memchr | 2.8.4 | Unlicense OR MIT |
| miniz_oxide | 0.9.1 | MIT OR Zlib OR Apache-2.0 |
| num-traits | 0.2.19 | MIT OR Apache-2.0 |
| proc-macro-crate | 3.5.0 | MIT OR Apache-2.0 |
| proc-macro-utils | 0.10.0 | MIT OR Apache-2.0 |
| proc-macro2 | 1.0.107 | MIT OR Apache-2.0 |
| prost | 0.14.6 | Apache-2.0 |
| prost-derive | 0.14.6 | Apache-2.0 |
| quote | 1.0.47 | MIT OR Apache-2.0 |
| rmp | 0.8.15 | MIT |
| rmp-serde | 1.3.1 | MIT |
| serde | 1.0.229 | MIT OR Apache-2.0 |
| serde_core | 1.0.229 | MIT OR Apache-2.0 |
| serde_derive | 1.0.229 | MIT OR Apache-2.0 |
| serde_json | 1.0.157 | MIT OR Apache-2.0 |
| simd-adler32 | 0.3.10 | MIT |
| smallvec | 1.16.6 | MIT OR Apache-2.0 |
| syn | 2.0.119 | MIT OR Apache-2.0 |
| syn | 3.0.10 | MIT OR Apache-2.0 |
| toml_datetime | 1.1.3+spec-1.1.0 | MIT OR Apache-2.0 |
| toml_edit | 0.25.21+spec-1.1.0 | MIT OR Apache-2.0 |
| toml_parser | 1.1.7+spec-1.1.0 | MIT OR Apache-2.0 |
| unicode-ident | 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 |
| wasi | 0.11.1+wasi-snapshot-preview1 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT |
| winnow | 1.0.5 | MIT |
| zmij | 1.0.23 | MIT |
