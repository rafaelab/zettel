# Zettel: M0 summary

Status: proposal for review; nothing is implemented.

- [inventory.md](inventory.md): what Zettel.jl does today, including suspected bugs.
- [model.md](model.md): data model, preservation, and interchange schema.
- [crates.md](crates.md): Rust crate evaluation.

## Decisions that are expensive to reverse

| Decision | Recommendation |
|---|---|
| Scope | A semantic record model plus a lossless BibTeX source layer |
| BibTeX parser | Custom; `biblatex` and `serde_bibtex` only for differential tests |
| JSON and YAML (required) | Keep reading them: versioned envelope for output, legacy bare list and string names accepted |
| Scalar values | Strings only, including `year` (changes the contract's example) |
| Names | Structured objects |
| Text | Unicode, with TeX markup retained |
| Macros | Kept; expansion on request |
| Month, journal, and field-order normalisation | Explicit operations, not on load (changes Zettel.jl behaviour) |
| Duplicate keys | Retained and reported; merging needs a stated policy |
| C ABI | Operations with options through `zettel_execute` |
| YAML crate | `serde-saphyr`, behind one module |

## Changes to the milestones in `.codex`

1. M2 also reads the current Zettel.jl JSON and YAML.
2. `.aux`/`.bbl` processing gets a milestone, no later than the CLI release (M5); the plan has none.
3. DOI retrieval (Crossref, DataCite) moves from M13 to before the Julia release (M12), which would otherwise lose a feature.
4. M3 starts with a differential test against `pybtex`, from which Zettel.jl inherits name splitting and macro expansion.

## Parallel work

Agents are defined in `.claude/agents/`, each prefixed `zettel-`. Haiku takes work with an existing specification or tests; Sonnet takes correctness-critical work.

| Wave | Milestones | Haiku | Sonnet | Gate |
|---|---|---|---|---|
| 0 | fixtures (no Rust needed) | fixtures | | cases reviewed |
| 2 | M1–M2 | | model, then json | schema frozen |
| 3 | M3–M4 | yaml, tex | names, bibtex-parser, bibtex-writer | all six conversions pass |
| 4 | M5–M6, `.aux`/`.bbl` | keys, cli (last) | operations, latex | behaviour settled |
| 5 | M7–M8, DOI retrieval | providers | ffi | tagged release |
| 6 | M9–M12, in `../Zettel.jl`, not here | | | install without Rust |

`zettel-reviewer` (Sonnet) runs at each gate. From wave 3, each agent works in its own git worktree, which requires the previous wave to be committed.
