# Contributing to SingAlong

Bug reports, ideas, translations and code are all welcome.

## Report a bug or suggest an idea

Open an [issue](https://github.com/Alexandre-Menigault/SingAlong/issues). For a bug, include:

- the SingAlong version and how you installed it (AppImage, binary or source);
- your distribution and desktop environment;
- the steps to reproduce it, what you expected and what happened.

For a large change, please open an issue before writing the code.

## Build

You need Rust 1.92 or later and the system packages listed in the [README](README.md#from-source).

    cargo run -p singalong-ui --release

To try a change without touching your own library database, add `-- --db /tmp/singalong-test.db`. Close any running SingAlong first, because only one instance can run at a time. Preferences and the saved queue are still shared with your installed copy.

## Project layout

    crates/core    tags, library, playlists, preferences, queue, audio engine, i18n
    crates/ui      Slint interface and MPRIS
    crates/cli     test command-line tool
    packaging/     .desktop file, icons, install and AppImage scripts
    site/          project page (GitHub Pages)

## Before opening a pull request

Run the same checks as the release workflow:

    cargo fmt --all --check
    cargo clippy --locked --workspace --all-targets -- -D warnings
    cargo test --locked --workspace

- `unsafe` code is not allowed.
- Use [Conventional Commits](https://www.conventionalcommits.org) for commit messages (`feat: …`, `fix: …`, `docs: …`).
- Keep one topic per pull request.

## Translations

Source strings are in English: `tr("…")` in Rust, `@tr("…")` in Slint.

**Fix or add a French string:** edit `crates/core/i18n/fr/LC_MESSAGES/singalong-ui.po`. A test fails if a source string has no French translation.

**Add a language:**

1. Add `crates/core/i18n/<code>/LC_MESSAGES/singalong-ui.po`.
2. In `crates/core/src/i18n.rs`, add the `Lang` variant and handle it everywhere `Lang::Fr` appears, including `lang()`, `set_lang()` and `tr()`, which currently assume two languages.
3. Check the plural rule in `crates/ui/src/app/format.rs`.
4. Add the language to the list in `crates/ui/ui/views/settings-view.slint`.

The coverage test (`crates/core/tests/i18n_coverage.rs`) only checks the French catalogue.

## License

SingAlong is released under the [MIT License](LICENSE). By contributing, you agree that your contribution is released under the same license.
