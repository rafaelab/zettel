# zettel

Rust port of the core of Zettel.jl (`../Zettel.jl`): `zettel-core`, `zettel-cli` (program `zettel`), `zettel-ffi` (C ABI, header in `crates/zettel-ffi/include/zettel.h`) and `zettel-providers` (Crossref and DataCite).

**The Julia wrapper does not go here.** It lives in `../Zettel.jl`. This repository holds only the Rust core, CLI, and C ABI.

## Sources, in order of precedence

1. `docs/design/README.md`: decisions and waves.
2. `docs/design/model.md`, `crates.md`, `inventory.md`.
3. `../Zettel.jl/.codex/`: original plan and contract.

## Rules

- JSON and YAML are first-class: read both the version 1 and the current Zettel.jl layouts.
- Do not modify `../Zettel.jl`, and add no Julia code here.
- Edit only the files your agent owns; report any change needed elsewhere.
- No new dependency beyond `docs/design/crates.md` without approval.
- Do not install tools, commit, or push unless asked.
- British spelling.
- Cargo is in `~/.cargo/bin`, which may not be on `PATH`: start commands with `export PATH="$HOME/.cargo/bin:$PATH"`.
- Before reporting, run `cargo test` and `cargo clippy`; say what you could not run.
- Do not use worktree isolation (the repository is in Dropbox).