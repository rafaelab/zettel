# zettel: data model and interchange design (M0)

Status: proposal for review. Nothing here is implemented.

Inputs: the plan, contract, and briefs in `Zettel.jl/.codex/`, and the current representation in `Zettel.jl/src/` (version 2.6.7) with `Zettel.jl/examples/data/`. Statements about current Zettel.jl behaviour come from reading the source; none was confirmed by running it, so each should become a fixture test before it is relied upon. The API inventory and the crate evaluation are separate documents.

Section 11 lists the choices that are expensive to reverse. Read it first if time is short.

## 1. Database management versus lossless BibTeX editing

These are two different products.

| | Database management | Lossless BibTeX editing |
|---|---|---|
| Unit of truth | Records (what an entry says) | The file (how it is written) |
| Typical operations | Merge, sort, deduplicate, search, convert | Fix one field, rename a key, add an entry |
| Success criterion | Semantic equivalence | Untouched bytes stay identical |
| Macros, comments, spacing | Resolved or ignored | Preserved |

**Recommendation: support both, in two layers, with one parser.**

1. A *syntax layer* (`SourceDocument`): a lossless tree over the BibTeX bytes. Every byte belongs to exactly one node, so that writing an unmodified document reproduces the input byte for byte.
2. A *semantic layer* (`Bibliography`): the format-independent model, obtained from the syntax layer by *lowering*. Each lowered entry and field remembers its node.

Source-preserving editing consists of edits applied to the syntax layer (set field, remove field, rename key, append entry, remove entry); only the affected nodes are rewritten. Database operations act on the semantic layer and are written canonically.

The parser must be lossless from the first version (M3), because retrofitting trivia into a parser that discards it usually means rewriting it. The editing *operations* can wait until M6.

JSON and YAML carry the semantic layer only. They do not carry whitespace or delimiter choices.

## 2. What survives

### 2.1 Summary table

Legend: **kept** (identical), **equiv** (same meaning, different spelling), **lost**, **blocked** (conversion fails unless loss is explicitly allowed; a diagnostic names each loss).

"Edit" is a source-preserving edit of *another* field or entry. "Format" is canonical BibTeX to BibTeX rendering. "B to J/Y" covers BibTeX to JSON and to YAML, which are identical by construction; likewise "J/Y to B". "J and Y" covers JSON to YAML and YAML to JSON. The last column is Zettel.jl 2.6.7.

| Feature | Example input | Edit | Format | B to J/Y | J/Y to B | J and Y | Zettel.jl today |
|---|---|---|---|---|---|---|---|
| Whitespace, alignment | `title   = {x}` | kept | lost (configured style) | lost | not applicable | lost | lost |
| Delimiters | `"x"`, `{x}`, `@article(...)` | kept | equiv | lost | chosen by writer | not applicable | lost |
| Free text, `%` lines | `% checked by me` | kept | kept | lost (reported) | not applicable | not applicable | lost |
| `@comment` block | `@comment{jabref-meta: x}` | kept | kept | kept | kept | kept | lost |
| `@preamble` | `@preamble{"\newcommand..."}` | kept | kept | kept | kept | kept | lost |
| `@string` definition | `@string{jn = "Example Journal"}` | kept | kept | kept | kept | kept | lost |
| Macro reference | `journal = jn` | kept | kept | kept (expression) | kept | kept | expanded |
| Concatenation | `jn # " B"` | kept | kept | kept (expression) | kept | kept | expanded |
| Month macro | `month = jan` | kept | kept | equiv (`"jan"`) | kept | kept | `01` |
| Entry type case | `@ARTICLE` | kept | equiv | equiv (`article`) | equiv | kept | equiv |
| Field name case | `archivePrefix` | kept | equiv | equiv (`archiveprefix`) | equiv | kept | equiv from BibTeX |
| Field order | `year` before `author` | kept | kept (reorder is opt-in) | kept | kept | kept | reordered |
| Entry order | any | kept | kept | kept | kept | kept | kept (unique keys) |
| Unknown field | `adsnote = {x}` | kept | kept | kept | kept | kept | kept |
| Unknown entry type | `@dataset` | kept | kept | kept | kept | kept | kept |
| Empty field | `note = {}` | kept | kept | kept (`""`) | kept | kept | dropped |
| Capitalisation braces | `{The {CMB}}` | kept | kept | kept | kept | kept | inner braces kept |
| Accent spelling | `K{\"o}rper` | kept | kept | equiv (`Körper`) | equiv | kept | equiv |
| Math | `$\nu_\mu$` | kept | kept | kept | kept | kept | kept, not verified in all cases |
| Dashes in pages | `891--921` | kept | kept | equiv (`891–921`) | equiv | kept | equiv |
| `--` in DOI or URL | `10.1/a--b` | kept | kept | kept | kept | kept | becomes an en dash |
| Institutional author | `{Pierre Auger Collaboration}` | kept | kept | kept (`literal`) | kept (braced) | kept | likely split into given and family |
| Truncated list | `and others` | kept | kept | kept | kept | kept | kept |
| Partial date | `year = 2026`, no month | kept | kept | kept | kept | kept | kept |
| Cross-reference | `crossref = {proc}` | kept | kept (parent stays after child) | kept | kept | kept | field kept, sorting can break it |
| Duplicate keys | two `@misc{a,}` | kept | kept (reported) | kept | kept (reported) | kept | last one wins |
| Duplicate field | `year` twice | kept | blocked | blocked | cannot arise | cannot arise | not checked |
| `extensions` members | `{"rating": 5}` | not applicable | not applicable | not applicable | blocked | kept | not supported |

"Kept" for `@comment`, `@preamble`, and free text under "Format" assumes that the canonical writer works from the syntax layer's top-level items. A writer fed only a `Bibliography` cannot keep free text.

### 2.2 One record through all the conversions

BibTeX input:

```bibtex
% checked by me
@string{jn = "Example Journal"}

@ARTICLE{example2026,
    Title   = "The {CMB} of K{\"o}ln",
    author  = {van der Waals, Johannes D. and {Pierre Auger Collaboration}},
    journal = jn # " B",
    month   = jan,
    note    = {}
}
```

BibTeX to JSON (the `%` line is dropped and reported):

```json
{
	"schemaVersion": 1,
	"strings": [{"name": "jn", "value": "Example Journal"}],
	"entries": [
		{
			"key": "example2026",
			"type": "article",
			"fields": {
				"title": "The {CMB} of Köln",
				"author": [
					{"prefix": "van der", "family": "Waals", "given": "Johannes D."},
					{"literal": "Pierre Auger Collaboration"}
				],
				"journal": {"concat": [{"macro": "jn"}, " B"]},
				"month": "jan",
				"note": ""
			}
		}
	]
}
```

BibTeX to YAML:

```yaml
schemaVersion: 1
strings:
  - {name: "jn", value: "Example Journal"}
entries:
  - key: "example2026"
    type: "article"
    fields:
      title: "The {CMB} of Köln"
      author:
        - {prefix: "van der", family: "Waals", given: "Johannes D."}
        - {literal: "Pierre Auger Collaboration"}
      journal: {concat: [{macro: "jn"}, " B"]}
      month: "jan"
      note: ""
```

JSON to YAML gives the YAML above, and YAML to JSON gives the JSON above; both are exact at the level of the model (YAML comments are lost and reported).

JSON to BibTeX and YAML to BibTeX give the same canonical file:

```bibtex
@string{jn = "Example Journal"}

@article{example2026,
	title = {The {CMB} of Köln},
	author = {van der Waals, Johannes D. and {Pierre Auger Collaboration}},
	journal = jn # " B",
	month = jan,
	note = {}
}
```

By default, non-ASCII letters are written as TeX commands, for classic 8-bit BibTeX, unless a BibTeX source typed some of them in UTF-8 (`Bibliography::isUtf8Source`); `texAccents` forces either spelling. JSON and YAML are always UTF-8. A second round trip must be a fixed point: render, parse, and render again must give identical bytes.

With `macros = expand`, `journal` becomes `"Example Journal B"` and `strings` is omitted; this is a reported, explicitly requested loss.

## 3. Types and invariants

Sketch only; names follow the Rust brief.

```rust
pub struct Bibliography {
	entries: Vec<Entry>,              // ordered; duplicate keys allowed
	strings: Vec<StringDefinition>,   // ordered; names unique ignoring ASCII case
	preambles: Vec<FieldValue>,
	comments: Vec<String>,            // @comment bodies only
	extensions: Extensions,
}

pub struct Entry {
	key: CitationKey,
	entryType: EntryType,             // Known(..) | Custom(String)
	fields: Fields,                   // ordered, unique under ASCII case folding
	extensions: Extensions,
}

pub enum FieldValue {
	Text(String),
	Names(NameList),
	Expression(Vec<Piece>),           // Piece = Macro(String) | Text(String)
}

pub struct NameList { names: Vec<Person>, truncated: bool }

pub enum Person {
	Personal { family: String, given: Option<String>, prefix: Option<String>, suffix: Option<String> },
	Literal(String),                  // institution, collaboration, or a name that must not be split
}

pub struct PartialDate { year: i32, month: Option<u8>, day: Option<u8> }   // derived view
pub struct Identifier { scheme: Scheme, value: String }                     // derived view
pub struct Diagnostic { code: Code, severity: Severity, message: String, location: Option<Location> }
```

Fields of public types are private; constructors and setters enforce the invariants. Field names in Rust code would follow Rust's `snake_case` convention if preferred; camelCase is shown to match the JSON.

### 3.1 Invariants

1. A `Bibliography` is an ordered sequence, never a map. A key index is a cache of type key to *list* of positions.
2. A citation key is non-empty and contains no whitespace, comma, or brace. Keys are compared exactly. Keys differing only in case are reported, because classic BibTeX treats citation keys case-insensitively.
3. Lookup by an ambiguous key is an error that lists the positions; it never picks one silently. Operations may address an entry by position.
4. Field names are unique within an entry under ASCII case folding. They are stored in ASCII lower case, whatever the format they were read from.
5. Only name fields hold `Names`: `author`, `editor`, `translator`, `collaboration`, `externalauthor`, `collaborationauthor` (the list in `entry.jl`). The set is configurable. A name field holds an `Expression` only when its source refers to a macro; a plain string given to a name field is parsed into `Names`.
6. `Personal.family` is non-empty. No part of a personal name contains the bare word `and` (any case) outside braces; a literal may contain it.
7. `others` is not a person; it sets `truncated`.
8. An `Expression` contains at least one `Macro`; otherwise it is `Text`.
9. Construction never normalises content. No journal expansion, month rewriting, or field reordering happens implicitly (Zettel.jl does all three in the `ZettelEntry` constructor).
10. All text is valid UTF-8. NFC normalisation is an explicit operation, never a side effect.
11. Entry types, field names, and macro names are what BibTeX reads back as one identifier: non-empty, not beginning with a digit, and without white space, control characters, U+FEFF, or any of `"` `#` `%` `'` `(` `)` `,` `=` `{` `}`. The types `comment`, `string`, and `preamble` (any case) are excluded. In permissive reading of a legacy layout an offending name is repaired with a diagnostic (offending characters become `_`, a leading digit gets `_` before it, a reserved type gets `_` after it, a blank type becomes `misc`, a blank field name `field`, and a repaired field name that collides gets `_2`, `_3`, and so on).
12. Macro names are defined at most once, ignoring ASCII case, because a definition holds for the whole `Bibliography`.

### 3.2 Arbitrary fields and unknown metadata

Any field name is accepted and kept. Unknown fields are `Text`, never interpreted or TeX-decoded. Non-bibliographic data that is not expressible in BibTeX (numbers, nested objects, provenance) lives in `extensions`, keyed by a namespace (`"zettel.provenance"`, `"myTool"`), at document or entry level. Unknown members anywhere else in a JSON or YAML document are errors in strict mode, so that typos such as `"feilds"` are not silently accepted. In permissive mode they are moved to `extensions."zettel.unknown"` with a diagnostic.

### 3.3 Personal and institutional names

- BibTeX reading applies BibTeX's three forms (`First von Last`, `von Last, First`, `von Last, Jr, First`) and its brace-depth rules.
- A name wholly enclosed in braces is `Literal`. Writing a `Literal` adds the braces back whenever the text would otherwise be split; BibTeX output braces it in every field but the collaboration ones.
- A name without a comma is also `Literal`, verbatim, if it has the word `collaboration` or `consortium` (or a plural), if it ends in `team`, `experiment`, `project`, or `group` after at least one other word, or if the whole of it (ignoring case, hyphens, and a leading `The`) is in the table of known collaborations. Bare `Pierre Auger` is the exception, and a name joined by `{ }` is never taken. `collaboration` and `collaborationauthor` never hold persons: a BibTeX value there is split at `and` and at commas (outside braces and parentheses), and every piece is `Literal`. The tables are shared with key generation (`crates/zettel-core/src/collaborations.rs`).
- A plural noun (`Collaborations`, `Consortia`) that several collaborations share is given out when a name line is split: `the ATLAS and CMS Collaborations` gives `ATLAS Collaboration` and `CMS Collaboration`. A preceding name (before `and`, or before a comma) takes the noun only if it is recognised as above (bare `Pierre Auger` included), starts with `the`, or is an acronym; a single word also does in a collaboration field. Names in braces, items of a name array that hold one name, and structured names are not changed.
- A part of a name line whose pieces between commas each carry a collaboration word is a list of names, not `Family, Given`; wherever one name is wanted, it is kept as one literal. In a series of two or more such collaborations, each loses a leading `the`, `for the`, or `on behalf of (the)`. Capitals are never changed.
- Two departures from BibTeX when splitting names: a TeX space inside a word (`Garc\'\i a`) does not split it, and the lower-case test for the `von` part uses the accented letter, not the command name (`\v{S}imkovic` is upper case). `\~` is an accent, not a tie.
- `given` is one string. BibTeX has no middle-name concept; `middleName` in `PersonName` is a Julia-side view.
- Parsing a free string is heuristic. A JSON or YAML name given as a string (legacy form) is parsed as one BibTeX name, with a diagnostic when it has no comma and more than one word.

Current behaviour to test before porting: `parseBibtexPerson` strips outer braces before splitting, so a braced institution appears to become `Collaboration, Pierre Auger`; the JSON writer also strips the braces that protect such names. The `PersonName` structure receives a `Jr` suffix as part of the given name, although the reconstructed string happens to survive.

### 3.4 Dates

`year`, `month`, `day`, and `date` remain ordinary text fields, stored as written (`"2026"`, `"in press"`, `"c. 1850"` are all legal). `PartialDate` is computed on demand from `date`, or else from `year`, `month`, `day`; unparseable values yield `None` and a warning from `validate`. A conflict between `date` and `year` is reported and never resolved automatically. Seasons, ranges, and uncertain dates (biblatex's extended forms) are kept as text and not interpreted in version 1.

### 3.5 Identifiers

DOI, arXiv (`eprint`, `archiveprefix`, `primaryclass`), ISBN, ISSN, ADS URL, and others remain fields. `identifiers()` returns typed views. Comparison normalises (DOIs are case-insensitive; a `https://doi.org/` prefix and ISBN hyphens are ignored), but the stored text changes only through an explicit `normalise`. Checksum or syntax failures are warnings.

### 3.6 Macros and concatenation

- `@string` definitions are stored in order. Macro names are compared case-insensitively, and the model refuses a second definition of a name.
- BibTeX allows a redefinition, which holds only for what follows it. The BibTeX reader (not yet written, wave 3) must keep the meaning of every entry: it renames the later definition (`j` becomes `j_2`, or `j_3` and so on, avoiding every name defined or referred to anywhere in the file), rewrites the references in all that follows (entries, preambles, and later definitions; a reference to `j` within the value of the new definition still means the old one), and warns with `bibtex.redefinedMacro`. A definition of a month abbreviation that follows a reference to the predefined macro is a redefinition in this sense.
- A value with a macro reference is an `Expression`. `resolve()` returns the expanded text, and search, sort, and deduplication use it.
- The twelve month abbreviations `jan` to `dec` are predefined by the standard styles. A `month` field that is exactly one of them is stored as `Text("jan")` and written bare. The distinction between `jan` and `{jan}` survives only in the syntax layer.
- An undefined macro is kept and reported; expanding it is an error.
- Journal commands such as `\apj` are TeX, not `@string` macros. They are kept as text; expansion (the table in `common.jl`) is an explicit normalisation.

### 3.7 Cross-references

`crossref` and `xdata` stay ordinary fields. `resolved(entry)` is a derived view that fills missing fields from the parent; nothing is materialised unless requested. Missing parents, cycles, and ambiguous parent keys are diagnostics. Canonical writing and sorting keep a parent after the entries that refer to it, as classic BibTeX requires. Version 1 implements BibTeX's same-name inheritance; biblatex's field mapping (for example, parent `title` to child `booktitle`) is deferred.

### 3.8 LaTeX and text

A text value is **Unicode with TeX markup**:

- `\`, `{`, `}`, `$`, and `~` have their TeX meaning;
- `&`, `%`, `#`, and `_` outside math are literal characters, escaped by the BibTeX writer and unescaped by the reader;
- *verbatim fields* (`doi`, `url`, `adsurl`, `file`, `eprint`, and unknown fields) are never decoded or escaped.

The reader decodes only what is unambiguous in text:

- accent commands, including letter accents followed by a space (`\v s`, `\c C`), accents on a dotless `\i` or `\j`, stacked accents (`\~{\^e}`), and `\textcommabelow`;
- letter commands (`\o`, `\ss`, `\oe`, `\dj`, `\th`, `\ng`, and their like) and text symbol commands (`\textendash`, `\textquoteright`, `\ldots`, and their like);
- `--` and `---`.

`\ensuremath{X}` outside math becomes `$X$`, in braces unless a group already surrounds it, so that the case of `X` stays protected. Inside math only the word `\ensuremath` is removed, so that the argument stays grouped. Everything else, including other commands and the content of math, is kept as written. This avoids claiming a general LaTeX-to-Unicode conversion that cannot be reversible.

Braces follow the rule of BibTeX's `change.case$`. A group that opens at the outermost level of a value with a backslash, such as `{\"O}`, is a *special character*: its case is still changed, so it protects nothing. The reader therefore removes the braces of a group that opens with a backslash and holds one command for a letter or a text symbol (`{\"O}` becomes `Ö`), at any depth, since an inner group adds no protection to the group around it. All other braces are kept (`{{\"O}}` becomes `{Ö}`, and `{NASA}` stays), and so are the braces of a command argument (`\emph{\'e}`). Conversely, `encodeTex` writes `{Ö}` as `{{\"O}}`.

This differs from `decodeTex`. Decoding is idempotent.

### 3.9 Duplicate keys

Ingestion keeps every entry and reports each collision. `validate` treats them as errors. Conversions preserve them, because JSON and YAML hold entries in an array. Merging and deduplication require an explicit policy (`error`, `keepFirst`, `keepLast`, `rename`, `combine`). This replaces the silent overwrite in `ZettelLibrary` and `push!`; the Julia wrapper has to define its own lookup rule in M9.

### 3.10 Absent, null, and empty

| State | Model | BibTeX | JSON and YAML |
|---|---|---|---|
| Absent | no field | no line | member missing |
| Empty text | `Text("")` | `note = {}` | `"note": ""` |
| Empty name list | `Names([])` | `author = {}` | `"author": []` (`""` accepted on input, in the standard six also by the schema) |
| Null | not representable | not expressible | `null` rejected |

In edit requests to `zettelExecute` (not in documents), `null` means "delete this field". Canonical writers never omit an empty field; `dropEmpty` is an explicit normalisation. In YAML, `note:` and `note: ~` are null and are rejected with a message that suggests `""`.

## 4. JSON schema, version 1

### 4.1 Rules

- `schemaVersion` is an integer; `1.0` is the same number to JSON Schema and is accepted. Any change that an older strict reader would reject, including a new optional member, increments it. Readers accept all earlier versions and reject later ones.
- Field values are strings, name arrays, or concatenations. Numbers are not part of the schema. Strict reading of version 1 rejects them; permissive reading, and the legacy layouts, convert integers to decimal strings with a diagnostic and reject non-integers and booleans. This departs from the contract's `"year": 2026`, which the current Zettel.jl reader also cannot accept (it calls `String` on each value).
- Version 1 is read as the schema says. A name is an object, never a string, and a name field holds a name array, a concatenation, or `""`. Permissive reading parses name strings and reports each one.
- The name fields of a version 1 document are `author`, `editor`, `translator`, `collaboration`, `externalauthor`, `collaborationauthor`, and those listed in the optional member `nameFields`. The reader's configured set is not used, so a document reads the same with any options. The writer lists, in lower case and sorted, every further field that holds names, and omits the member if there is none. It refuses a bibliography with plain text in one of these fields (`convert.textInNameField`), which a document cannot express.
- Member order is significant for presentation: writers keep field order, although the JSON specification does not guarantee it. Parsers must preserve insertion order and must detect duplicate member names.
- Canonical output: UTF-8 without BOM, LF endings, tab indentation, final newline, members in the order shown in the schema, `extensions` keys sorted, empty optional containers omitted.

### 4.2 Schema

The file is `schemas/zettel-v1.schema.json`.

```json
{
	"$schema": "https://json-schema.org/draft/2020-12/schema",
	"title": "zettel bibliography, version 1",
	"$comment": "The core also checks what JSON Schema cannot express; see docs/design/model.md section 4.2. In particular, no macro name is defined twice in `strings`, ignoring ASCII case.",
	"type": "object",
	"required": ["schemaVersion", "entries"],
	"additionalProperties": false,
	"properties": {
		"schemaVersion": {"const": 1},
		"nameFields": {
			"description": "Fields holding names, beyond author, editor, translator, collaboration, externalauthor, and collaborationauthor.",
			"type": "array",
			"items": {"$ref": "#/$defs/name"}
		},
		"strings": {
			"description": "No name may be defined twice, ignoring ASCII case; the core checks this.",
			"type": "array",
			"items": {"$ref": "#/$defs/stringDefinition"}
		},
		"preambles": {"type": "array", "items": {"$ref": "#/$defs/text"}},
		"comments": {"type": "array", "items": {"type": "string"}},
		"entries": {"type": "array", "items": {"$ref": "#/$defs/entry"}},
		"extensions": {"type": "object"}
	},
	"if": {"not": {"required": ["nameFields"]}},
	"then": {
		"properties": {
			"entries": {
				"items": {
					"properties": {
						"fields": {
							"patternProperties": {"^([Aa][Uu][Tt][Hh][Oo][Rr]|[Ee][Dd][Ii][Tt][Oo][Rr]|[Tt][Rr][Aa][Nn][Ss][Ll][Aa][Tt][Oo][Rr]|[Cc][Oo][Ll][Ll][Aa][Bb][Oo][Rr][Aa][Tt][Ii][Oo][Nn]|[Ee][Xx][Tt][Ee][Rr][Nn][Aa][Ll][Aa][Uu][Tt][Hh][Oo][Rr]|[Cc][Oo][Ll][Ll][Aa][Bb][Oo][Rr][Aa][Tt][Ii][Oo][Nn][Aa][Uu][Tt][Hh][Oo][Rr])$": true},
							"additionalProperties": {"$ref": "#/$defs/text"}
						}
					}
				}
			}
		}
	},
	"$defs": {
		"name": {
			"description": "A name that BibTeX can write: a field or macro name, or an entry type.",
			"type": "string",
			"pattern": "^[^\\s\\u0000-\\u001f\\u007f-\\u009f\"#%'(),={}0-9][^\\s\\u0000-\\u001f\\u007f-\\u009f\"#%'(),={}]*$"
		},
		"entry": {
			"type": "object",
			"required": ["key", "type", "fields"],
			"additionalProperties": false,
			"properties": {
				"key": {"type": "string", "pattern": "^[^\\s\\u0085,{}]+$"},
				"type": {"$ref": "#/$defs/name", "not": {"pattern": "^([Cc][Oo][Mm][Mm][Ee][Nn][Tt]|[Ss][Tt][Rr][Ii][Nn][Gg]|[Pp][Rr][Ee][Aa][Mm][Bb][Ll][Ee])$"}},
				"fields": {
					"type": "object",
					"propertyNames": {"$ref": "#/$defs/name"},
					"patternProperties": {"^([Aa][Uu][Tt][Hh][Oo][Rr]|[Ee][Dd][Ii][Tt][Oo][Rr]|[Tt][Rr][Aa][Nn][Ss][Ll][Aa][Tt][Oo][Rr]|[Cc][Oo][Ll][Ll][Aa][Bb][Oo][Rr][Aa][Tt][Ii][Oo][Nn]|[Ee][Xx][Tt][Ee][Rr][Nn][Aa][Ll][Aa][Uu][Tt][Hh][Oo][Rr]|[Cc][Oo][Ll][Ll][Aa][Bb][Oo][Rr][Aa][Tt][Ii][Oo][Nn][Aa][Uu][Tt][Hh][Oo][Rr])$": {"$ref": "#/$defs/nameValue"}},
					"additionalProperties": {"$ref": "#/$defs/value"}
				},
				"extensions": {"type": "object"}
			}
		},
		"value": {
			"anyOf": [
				{"$ref": "#/$defs/text"},
				{"$ref": "#/$defs/names"}
			]
		},
		"nameValue": {
			"anyOf": [
				{"$ref": "#/$defs/names"},
				{"$ref": "#/$defs/concatenation"},
				{"const": ""}
			]
		},
		"names": {"type": "array", "items": {"$ref": "#/$defs/person"}},
		"text": {
			"anyOf": [
				{"type": "string"},
				{"$ref": "#/$defs/concatenation"}
			]
		},
		"concatenation": {
			"type": "object",
			"required": ["concat"],
			"additionalProperties": false,
			"properties": {
				"concat": {
					"type": "array",
					"contains": {"type": "object"},
					"items": {
						"anyOf": [
							{"type": "string"},
							{
								"type": "object",
								"required": ["macro"],
								"additionalProperties": false,
								"properties": {"macro": {"$ref": "#/$defs/name"}}
							}
						]
					}
				}
			}
		},
		"person": {
			"oneOf": [
				{
					"type": "object",
					"required": ["family"],
					"additionalProperties": false,
					"properties": {
						"prefix": {"type": "string"},
						"family": {"type": "string", "pattern": "[^\\s\\u0085]|\\ufeff"},
						"suffix": {"type": "string"},
						"given": {"type": "string"}
					},
					"if": {"properties": {"family": {"const": "others"}}},
					"then": {
						"anyOf": [
							{"required": ["prefix"]},
							{"required": ["suffix"]},
							{"required": ["given"]}
						]
					}
				},
				{
					"type": "object",
					"required": ["literal"],
					"additionalProperties": false,
					"properties": {
						"literal": {"type": "string", "pattern": "[^\\s\\u0085]|\\ufeff", "not": {"const": "others"}}
					}
				},
				{
					"type": "object",
					"required": ["others"],
					"additionalProperties": false,
					"properties": {"others": {"const": true}}
				}
			]
		},
		"stringDefinition": {
			"type": "object",
			"required": ["name", "value"],
			"additionalProperties": false,
			"properties": {
				"name": {"$ref": "#/$defs/name"},
				"value": {"$ref": "#/$defs/text"}
			}
		}
	}
}
```

Constraints that JSON Schema cannot express, checked by the core:

- no macro name is defined twice in `strings`, ignoring ASCII case;
- field names are unique ignoring ASCII case, and no object repeats a member;
- when `nameFields` is present, a name array occurs only in the standard six fields and those listed, and a listed field takes no non-empty string (without `nameFields` the schema checks the former);
- `others` occurs at most once, as the last element;
- no part of a personal name holds the word `and` outside braces;
- integers fit in 64 bits, and the limits of the JSON parser on nesting depth and number size hold.

### 4.3 Compatibility with existing Zettel.jl files

Zettel.jl writes a bare array of `{key, type, fields}`, with names as `"Last, First"` strings and every other value as a string; it also reads a single entry object. YAML has the same shapes. There is no version marker.

| Input shape | Treatment |
|---|---|
| Object with `schemaVersion` | Version 1 (or later) rules |
| Bare array | Legacy document |
| Object with `key`, `type`, `fields` | Legacy single entry |
| Name array of strings | Each parsed as one BibTeX name; `"others"` sets truncation |
| Name field as one string | Split on ` and ` |

Legacy shapes are accepted by the reader permanently and are not part of the version 1 schema. Their name fields are the reader's configured set, by default the standard six. `others` and institutions need care: a legacy string without a comma (`"LIGO Scientific Collaboration"`) in `collaboration` or `collaborationauthor` is taken as `literal`; in `author` it is recognised as a collaboration and taken as `literal`, as in section 3.3, and only another name with several words (`"Max Planck Society"`) is ambiguous and reported.

For output, `--profile zetteljl2` writes the legacy shape: bare array, name strings (literals braced only if needed to prevent splitting, a change from today's output), no `strings` or `extensions`. Macros are expanded. Anything that cannot be expressed is blocked unless loss is allowed. Note that this profile cannot distinguish a braced institution reliably for Zettel.jl 2.x, and that Zettel.jl 2.x drops empty fields and re-normalises months and journals on reading.

Zettel.jl parses the `.jsonl` extension as ordinary JSON. zettel reads and writes it as JSON Lines: one entry object per line, in the shape of the chosen layout, with `extensions` allowed. What belongs to the whole document (`strings`, `preambles`, `comments`, `extensions`) is a loss. An input whose first line is not an object by itself is read as one JSON document, so that Zettel.jl files still read. CSL-JSON is a different format and is out of scope.

### 4.4 YAML

YAML represents the same tree. Accept one document; reject anchors, aliases, custom tags, merge keys, and duplicate mapping keys. In string positions, a plain scalar is read as its literal source text (`volume: 1.10` stays `"1.10"`, `number: 010` stays `"010"`), so the YAML library must expose the unresolved scalar. `null` forms are rejected (section 3.10). Canonical output double-quotes every string.

## 5. Loss policy and diagnostics

Losses fall into two classes.

- **Presentation** (whitespace, delimiters, accent spelling, type case, free text between entries, YAML comments): never blocks. Dropped text is reported at `info` level.
- **Data** (macro structure when expansion was not requested, duplicate fields, `extensions` into BibTeX, numbers or unknown members, unrepresentable values): blocks, unless `allowLoss` names the diagnostic codes or is `all`.

A diagnostic is `{code, severity, message, location, entry, field}`, where `location` holds byte offset, line, and column when the input was text. Codes are stable strings (`bibtex.undefinedMacro`, `convert.lossExtensions`) and are part of the versioned contract. Strict mode is the default. Permissive mode reports every repair.

Encoding: input must be UTF-8 (a BOM is accepted, recorded in the syntax layer, and not emitted by canonical writers). Other encodings are rejected with a diagnostic instead of being guessed.

## 6. Cargo workspace and boundaries

```text
Zettel/
├── Cargo.toml                 (workspace)
├── crates/
│   ├── zettel-core/src/
│   │   ├── model/             bibliography, entry, value, person, date, identifier
│   │   ├── formats/           bibtex (lexer, parser, lowering, writer), json, yaml, legacy
│   │   ├── latex/             .aux, .bbl, bibliography styles
│   │   ├── operations/        execute, validate, normalise, merge, search, sort, deduplicate, keys
│   │   ├── error.rs, names.rs, tex.rs
│   ├── zettel-cli/            argument parsing, files, streams, exit codes, HTTP transport
│   ├── zettel-ffi/            cdylib, include/zettel.h
│   └── zettel-providers/      DOI requests and responses (no network access)
└── schemas/zettel-v1.schema.json
```

Dependency direction: the providers and the FFI depend on the core only; the CLI on the core and, for DOI retrieval, the providers. The core does no file or network access, prints nothing, and holds no global state.

Core entry points:

```rust
pub fn parse(input: &[u8], format: Format, options: &ParseOptions) -> Result<Parsed<Bibliography>, Failure>;
pub fn render(bib: &Bibliography, format: Format, options: &RenderOptions) -> Result<Parsed<Vec<u8>>, Failure>;
pub fn execute(request: &Request) -> Result<Response, Failure>;
// Source-preserving path, BibTeX only.
pub fn parseSource(input: &[u8]) -> Result<SourceDocument, Failure>;
```

`Parsed<T>` carries the value and its diagnostics; `Failure` carries diagnostics.

**CLI.** A thin mapping of the core: `--from`, `--to`, `--profile`, `--macros keep|expand`, `--allow-loss <codes>`, `--permissive`, `--diagnostics text|json`. Suggested exit codes: 0 success; 1 invalid input; 2 usage error; 3 conversion blocked by the loss policy; 4 input or output failure. Writing to the input file requires `--in-place`.

**C ABI.** `crates/zettel-ffi/include/zettel.h` is authoritative. ABI version 1 has seven functions: `zettelAbiVersion`, `zettelParse`, `zettelRender`, `zettelExecute`, `zettelBuildDoiRequest`, `zettelParseDoiResponse`, and `zettelResultFree`. `zettelParse` and `zettelRender` are strict; the only option is the choice of accents of `zettelRender` (`zettelTexAccents*`), and all other options go through `zettelExecute`. Diagnostics accompany success as well as failure, always as a JSON array:

```c
typedef struct {
    int32_t status;
    ZettelBuffer output;
    ZettelBuffer diagnostics;
} ZettelResult;
```

Status codes: 0 success, 1 invalid data, 2 usage, 3 blocked by the loss policy, 4 reserved (I/O), 5 internal. Inputs are limited to 256 MiB. Every request carries `protocolVersion`. Empty buffers are `{NULL, 0}`. The library has no shared mutable state, so concurrent calls are safe.

**Julia boundary.** Only the semantic model crosses it. For source-preserving edits, Julia passes the original bytes and a list of edits to an `edit` operation and receives new bytes; Rust retains nothing between calls, so no handles are needed. This costs a reparse per call, to be measured (batch the edits).

## 7. Required tests (acceptance criteria)

- Byte identity: parse and write every corpus file without edits.
- Locality: after one edit, bytes outside the edited node are unchanged.
- Semantic round trip for all six directed conversions.
- Canonical fixed point: a second render is identical.
- Legacy corpus: `examples/data` and Zettel.jl outputs load, and `--profile zetteljl2` output loads in Zettel.jl.
- Note that `examples/data` contains no `@string`, `@preamble`, `@comment`, or `crossref`, so new fixtures are needed for all of them, and for institutional authors, particles, suffixes, and duplicates.

## 8. Intended differences from Zettel.jl 2.x

Each is user-visible and should be listed in the wrapper's changelog: no implicit month, journal, or field-order normalisation; duplicate keys retained; empty fields retained; braced institutions kept whole; verbatim fields not TeX-decoded; structured names in JSON and YAML; strict rejection of malformed input.

## 9. Not covered by the model

Citation styles and `.bbl`/`.aux` handling (`styles/`, `texAux.jl`) are a large part of the current package and are absent from the Rust plan. Whether they stay in Julia, move to Rust later, or are dropped needs a decision; the model above gives them everything they read today.

## 10. Uncertainties

- The behaviour of Zettel.jl and pybtex described here has not been executed.
- The exact classic-BibTeX rules for name splitting, duplicate fields, and brace-protected case should be checked against `bibtex.web` or the BibTeX documentation when writing fixtures.
- Whether available YAML and JSON crates expose raw scalars, preserve order, and detect duplicates is for the crate evaluation.

## 11. Expensive-to-reverse choices

| # | Question | Options | Recommendation |
|---|---|---|---|
| 1 | Scope | (a) database only; (b) lossless editor only; (c) both, two layers | (c); lossless parser in M3, edit operations in M6 |
| 2 | Name representation in v1 | (a) strings, as today; (b) structured objects, legacy strings accepted | (b) |
| 3 | Text encoding in values | (a) raw LaTeX; (b) plain Unicode, markup discarded; (c) Unicode with TeX markup | (c) |
| 4 | Macros in interchange | (a) always expand; (b) keep as `concat` by default; (c) source layer only | (b) |
| 5 | Scalar types | (a) strings only; (b) typed numbers and dates | (a), with derived typed accessors |
| 6 | Document envelope | (a) bare array; (b) versioned object, array accepted on input | (b) |
| 7 | Unknown members | (a) ignore; (b) allow anywhere; (c) strict core plus `extensions` | (c) |
| 8 | Implicit normalisation | (a) keep Zettel.jl behaviour; (b) explicit operations only | (b) |
| 9 | Duplicate keys | (a) reject; (b) last wins; (c) retain, report, require a policy | (c) |
| 10 | C ABI surface | (a) contract as written; (b) single `execute` plus diagnostics buffer | (b) |
| 11 | Field name case | (a) lowercase everywhere; (b) lowercase from BibTeX only, preserve in JSON and YAML | (a); Julia's `getField` lowercases the query, so mixed-case JSON keys are invisible to it today |

Less costly, but still open:

| Question | Options | Recommendation |
|---|---|---|
| Default output encoding in BibTeX | UTF-8; TeX commands | TeX commands, unless the BibTeX source typed UTF-8 letters; `texAccents` overrules |
| biblatex support in v1 | full; pass-through | pass-through: fields kept, not interpreted |
| Citation rendering | Julia; Rust; dropped | stays in Julia for now |
| Non-UTF-8 input | reject; transcode on request | reject |
