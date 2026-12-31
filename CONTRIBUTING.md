# Contributing to Doca

[Português](CONTRIBUTING.pt-BR.md)

Thanks for helping. Bug reports, ideas, translations of these guides and code are all welcome, in English or Portuguese.

## Report a bug or suggest something

Open an [issue](https://github.com/caionunespn/doca/issues). For a bug, say which version you use (right-click the dock, **About Doca**), what you did, what happened and what you expected. Screens, scaling and dock position matter for visual bugs, so a screenshot helps. Hide anything private in it first.

Security problems go [here, in private](https://github.com/caionunespn/doca/security/advisories/new), not in an issue.

## Before you write code

- **Small fix:** just open a pull request.
- **New feature or visual change:** open an issue first, so nobody spends a weekend on something that will not be merged.

[Architecture](docs/ARCHITECTURE.md) explains how the parts fit together.

## Set up

You need 64-bit Windows 11 and [Rust](https://rustup.rs) stable. Either toolchain works:

- `x86_64-pc-windows-msvc`, with the Visual Studio C++ Build Tools. The checks on GitHub and the published versions use this one.
- `x86_64-pc-windows-gnullvm`, with llvm-mingw on the PATH.

```sh
git clone https://github.com/caionunespn/doca
cd doca
cargo test --workspace
```

## See it running

Most parts have an example that opens only that part, with made-up data, and closes by itself:

```sh
cargo run -p doca-dock --example dock -- 10
cargo run -p doca-launchpad --example launchpad -- 10
cargo run -p doca-panel --example panel
```

The comment at the top of each file in `crates/*/examples` lists its options.

To run all of Doca, quit the installed one first: only one can be open, and the second closes without a message. Then:

```sh
cargo run -p doca -- --ao-lado --segundos 60
```

`--ao-lado` keeps the Windows taskbar visible and does not save your settings. `--segundos` closes Doca after that time. If the Windows taskbar ever fails to come back, run `cargo run -p doca -- --restaurar`.

## Rules that are not negotiable

- **The taskbar always comes back**, whatever fails.
- **Private things stay private.** What people copy, type or receive as a notification never goes to disk, logs or the network. The one exception is the notes widget, kept in a file on the same computer. That includes test output.
- **Only `update` uses the internet**, and only to talk to GitHub.
- **No admin rights and no code injected** into other programs.
- **No GPL code**, not even adapted. Doca is MIT. Say in the pull request where any borrowed code came from.
- **Never block the interface thread.** Anything slow, such as disk, COM calls to other programs or decoding, runs on another thread.

## Style

- The code and its comments are in English. The names saved in `config.json` stay in Portuguese through `#[serde(rename)]`: changing one would lose settings people already have.
- A comment says why, in one line, when the code cannot show it.
- Do the smallest thing that fully works. No options or layers for later.
- Logic with a decision in it gets a small test. What can only be seen gets an example.
- New dependencies need a good reason.

## Translate

Texts live in the code in Portuguese, inside `t("…")` or `tf("… {}", …)`. Each file in `crates/i18n/texts` has the other languages: a line with `> ` and the Portuguese text, and the translation on the next line.

- To fix a translation, edit that line. You do not need to know Rust.
- Keep every `{}`; it becomes a name or a number. If your language needs another order, number them all, as in `{2} {1}`. `\n` is a line break.
- For a new text, add it to all the files. `cargo test -p doca-i18n` lists what is missing.
- To see it, run an example with `DOCA_LANG` set. In PowerShell: `$env:DOCA_LANG = "de-DE"; cargo run -p doca-dock --example dock -- 10 settings`.
- For a new language, also add it to `LANGUAGES` and `of_language` in `crates/i18n/src/lib.rs`, `Language` in `crates/types` and `installer/doca.iss`.

Most of these translations have not been reviewed by a native speaker yet, so corrections are very welcome.

## Open the pull request

Run what the checks run:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings -A clippy::type_complexity
cargo test --workspace --locked
```

A few tests show something on the screen, such as a notification or another desktop, and only run on request:
`cargo test -p doca-notices -- --ignored` and `cargo test -p doca -- --ignored`.

Then push a branch to your fork and open the pull request. The template asks what changes, how you checked it and a few safety questions; add a screenshot or video if it changes what people see. CodeRabbit comments automatically and can be wrong: answer it when you disagree. A person decides and merges.

By contributing, you agree that your code is released under the [MIT license](LICENSE).
