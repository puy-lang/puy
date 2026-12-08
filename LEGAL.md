# Licensing and intellectual property

Puy is licensed under the [MIT License](LICENSE). This page summarizes how the project
keeps its source free of material it may not redistribute. It is not legal advice.

## Clean-room implementation

Puy follows the syntax and the names of the standard library of the Object Pascal that
Delphi made familiar. It matches only the language and the names of the interfaces;
under Japanese copyright law, where Puy is developed, programming languages and
interface conventions are not protected as works. The implementation itself is
written from Puy's own specifications:

- No source code or documentation text of Delphi or Free Pascal is used, quoted or
  reproduced, and their runtime libraries are not rewritten from memory.
- The Free Pascal test suite is not included. Some test cases in `tests/diff/` are
  checked against the output of other compilers run as binaries; only the output of
  Puy's own test programs is recorded, never compiler messages.
- The formats Puy reads and writes (Markdown, JSON, TOML, HTTP, zlib and others) are
  implemented from their public specifications, without reading the source code of
  existing implementations.

## Specifications and test data

- The CommonMark and GFM specifications and their examples are licensed under CC BY-SA
  4.0 and are not included in this repository. The tests of `puy-markdown` read them from
  paths given in environment variables (and do nothing without them); the development
  repository downloads a pinned version (checked by SHA-256) for them. Only the numbers of
  the examples that are known to fail are kept, with a reason written for Puy.
- The unit tests and test cases are written for Puy and do not copy the examples of the
  specifications.

## Third-party data

Some tables in the source are generated from third-party data. Each generated file starts
with its source and license, and [NOTICE](NOTICE) collects them:

| Data | Used for | License |
|---|---|---|
| Unicode Character Database | character categories, numeric values, Markdown punctuation | Unicode License V3 |
| Unicode CLDR | the plural rules written by `puy i18n init` | Unicode License V3 |
| HTML Standard (`entities.json`) | named character references in Markdown | BSD 3-Clause (portions in source code of the CC BY 4.0 standard) |

The crates Puy depends on are not included in this repository. Only crates under
permissive licenses (MIT, Apache-2.0, BSD, ISC, Zlib, Unicode-3.0, CDLA-Permissive-2.0)
are used; `deny.toml` lists them and is checked before each release. SQLite, which the
native runtimes build from the sources bundled with the `libsqlite3-sys` crate, is in the
public domain.

## Trademarks

Delphi is a trademark of Embarcadero Technologies. Puy is not affiliated with or endorsed
by Embarcadero Technologies, the Free Pascal project or GitHub. Their names are used only
to describe compatibility, such as "Delphi-compatible" or "follows GitHub Flavored
Markdown".
