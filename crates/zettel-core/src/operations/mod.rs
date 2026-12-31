//! The operations: what you can do with a bibliography once it is in the model.
//!
//! There are two ways in.
//! Call the function of one operation, listed below, on a [`Bibliography`](crate::Bibliography).
//! Or describe the whole task (input texts, operation, output format) as a request to [`execute`](mod@execute), which is what the `zettel` program does.
//!
//! In a sensible reading order, from the operations that only look to those that change the most:
//!
//! | Module | What it does |
//! |---|---|
//! | [`validate`](mod@validate) | checks a bibliography |
//! | [`search`](mod@search) | finds entries |
//! | [`sort`](mod@sort) | puts entries in order |
//! | [`normalise`](mod@normalise) | tidies months, journal abbreviations, field order, and empty fields |
//! | [`keys`] | builds one citation key |
//! | [`rekey`] | gives new keys to the entries of a bibliography |
//! | [`deduplicate`](mod@deduplicate) | finds entries that describe one work, and resolves them |
//! | [`merge`](mod@merge) | joins several bibliographies |
//! | [`execute`](mod@execute) | offers all of the above as one request and response |
//!
//! None of them changes a value implicitly, and none removes an entry or a field without reporting it.
//! Where entries compete for one place, you state a policy that says which wins.

pub mod deduplicate;
pub mod execute;
pub mod keys;
pub mod merge;
pub mod normalise;
pub mod rekey;
pub mod search;
mod shared;
pub mod sort;
pub mod validate;

pub use shared::{KeyChange, Prefer};


// --------------------------------------------------------------------------------------------- //
