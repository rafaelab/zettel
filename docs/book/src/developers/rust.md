# Using zettel as a Rust library

If you write a Rust program that handles bibliographies, you can call the code behind zettel directly instead of running the program and reading its output. That code is the `zettel-core` package (a *crate*, in Rust's vocabulary). If your program is in another language, see [calling zettel from C](c.md) instead.

You need Cargo, Rust's build tool, with Rust 1.89 or newer. You also need a copy of the zettel repository: in your `Cargo.toml`, point to the package by its path.

```toml
[dependencies]
zettel-core = { path = "path/to/zettel/crates/zettel-core" }
```

The library works on text that you give it. It opens no file, uses no network, and prints nothing, so reading and saving files is your program's job.

## Read a bibliography

This program lists the keys, titles, and authors of a BibTeX file. It was run with `library.bib` from `examples/query/` of the repository.

```rust
use zettel_core::names::spellName;
use zettel_core::{Failure, FieldValue, Format, ParseOptions, parse};

fn main() -> Result<(), Failure> {
	let text = std::fs::read("library.bib").expect("cannot read library.bib");
	let parsed = parse(&text, Format::Bibtex, &ParseOptions::default())?;

	for diagnostic in &parsed.diagnostics {
		eprintln!("{}: {}", diagnostic.getCode(), diagnostic.getMessage());
	}
	for entry in parsed.value.getEntries() {
		let title = entry.get("title").and_then(FieldValue::getTextValue);
		println!("{}: {}", entry.getKey(), title.unwrap_or("(no title)"));

		// A list of authors is not text: it holds one item per person.
		if let Some(FieldValue::Names(list)) = entry.get("author") {
			let names: Vec<String> = list.getNames().iter().map(spellName).collect();
			println!("    {}", names.join("; "));
		}
	}
	return Ok(());
}
```

```text
einstein1905a: Zur Elektrodynamik bewegter Körper
    Einstein, A.
wavemechanics: Quantisierung als Eigenwertproblem
    Schrödinger, E.
...
oxford2: Quantum gravity 2: a second Oxford symposium
```

Three ideas in it recur throughout the library.

- `parse` returns two things: the **value**, here a `Bibliography`, and the **diagnostics**, which are the warnings and notes raised on the way. Each has a fixed code, so your program can act on it without reading the message.
- When there is no value to return, you get a `Failure`, which holds the diagnostics that explain why.
- The accents written as TeX commands in the file (`K\"orper`) arrive as letters (`Körper`).

## Change it and write it back

Operations live in `zettel_core::operations`. They take a bibliography, and they report what they did as diagnostics. This program sorts the entries by year and writes a new file.

```rust
use zettel_core::operations::sort::{SortOptions, sort};
use zettel_core::{Failure, Format, ParseOptions, RenderOptions, parse, render};

fn main() -> Result<(), Failure> {
	let text = std::fs::read("library.bib").expect("cannot read library.bib");
	let parsed = parse(&text, Format::Bibtex, &ParseOptions::default())?;
	let mut bibliography = parsed.value;

	let options = SortOptions { by: vec!["year".to_owned()], descending: false };
	let mut diagnostics = parsed.diagnostics;
	diagnostics.extend(sort(&mut bibliography, &options));

	let written = render(&bibliography, Format::Bibtex, &RenderOptions::default())?;
	diagnostics.extend(written.diagnostics);
	for diagnostic in &diagnostics {
		eprintln!("{}: {}", diagnostic.getCode(), diagnostic.getMessage());
	}
	std::fs::write("sorted.bib", written.value).expect("cannot write sorted.bib");
	return Ok(());
}
```

The new file starts like this.

```bibtex
@article{einstein1905a,
	author = {Einstein, A.},
	title = {Zur Elektrodynamik bewegter K{\"o}rper},
	doi = {10.1002/andp.19053221004},
	number = {10},
	pages = {891--921},
	volume = {322},
	adsurl = {https://ui.adsabs.harvard.edu/abs/1905AnP...322..891E},
	journal = {Annalen der Physik},
	month = {01},
	year = {1905}
}

@phdthesis{finsler-thesis,
...
```

The layout differs from that of the input, because `render` writes BibTeX in one standard form. Text between entries, such as `%` comment lines, is not part of a `Bibliography` and therefore does not reach the output. Reading reports this as `bibtex.lossFreeText`. The example writes to a new file for that reason: before you write over a source, check whether any diagnostic answers `true` to `isDiscardingInput()`. The zettel program adds that safeguard itself; the library leaves it to you.

For another format, replace `Format::Bibtex` in the call to `render` by `Format::Json` or `Format::Yaml`.

## Requests: one function for everything

The program itself mostly goes through `execute`, in `zettel_core::operations::execute`. You give it a `Request`, which names an operation, the input texts, and the output format, and it returns the output, a report, and the diagnostics. It is useful when the choice of operation is made while your program runs, or when requests arrive as JSON (`Request::parseJson`).

## If something goes wrong

A `Failure` returned from `main`, as in the examples above, is printed in Rust's long internal form. Printing it with `println!("{failure}")` gives one line of codes and messages. For `examples/clean/damaged.bib`, a file broken on purpose, that line is as follows.

```text
bibtex.syntax: expected `,` or the end of the entry; bibtex.lossFreeText: text outside entries is not part of the bibliography; model.duplicateField: field "year" is repeated: the first one is kept
```

| What you see | What to do |
|---|---|
| Reading fails on a damaged file | Repair the file, or read it with `ParseOptions { permissive: true, ..ParseOptions::default() }`, which keeps what it can and reports each repair as a warning. Entries it cannot read are left out |
| Writing fails with a code that starts with `convert.` | The output format cannot hold something in your data. `RenderOptions::allowLoss` states which losses you accept; by default, none |
| `getTextValue()` returns `None` for a field that exists | The field holds a list of names, or refers to an `@string` abbreviation. For the latter, `Bibliography::resolve` gives the full text |

Function names are written `likeThis`, which is unusual for Rust but deliberate in this code.

Every type and function is listed in the [API reference](../api/zettel_core/index.html), which is generated from the comments in the code. Start with [how the code is organised](overview.md) if you want to find your way in the source.
