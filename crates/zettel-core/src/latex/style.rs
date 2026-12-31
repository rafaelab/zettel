//! The bibliography styles of `src/styles/*.jl`.

use serde::{Deserialize, Serialize};

/// The order of the entries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Order {
	/// As cited.
	Cite,
	/// By author, year, title, and key.
	Alpha,
}

/// The label of `\bibitem`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Labels {
	Numeric,
	/// The first three letters of the first author and the last two of the year.
	Alpha,
}

/// The text of an entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Variant {
	/// Authors, title, and publication data, according to the entry type.
	Plain,
	/// Every field as `name: value`.
	Full,
}

/// How a `.bbl` is laid out. A style of one's own is a value of this type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Style {
	pub order: Order,
	pub labels: Labels,
	pub variant: Variant,
}

impl Style {
	/// The names that [`Style::named`] knows.
	pub const nameList: [&str; 9] = ["abntex2-alpha", "abntex2-num", "alpha", "full", "ieeestr", "jhep", "plain", "revtex", "unsrt"];

	/// A style of Zettel.jl, ignoring case.
	pub fn named(name: &str) -> Option<Self> {
		use {Labels as L, Order as O};
		let (order, labels, variant) = match name.to_ascii_lowercase().as_str() {
			"plain" => (O::Alpha, L::Numeric, Variant::Plain),
			"alpha" | "abntex2-alpha" => (O::Alpha, L::Alpha, Variant::Plain),
			"unsrt" | "ieeestr" | "jhep" | "revtex" | "abntex2-num" => (O::Cite, L::Numeric, Variant::Plain),
			"full" => (O::Alpha, L::Numeric, Variant::Full),
			_ => return None,
		};
		Some(Self { order, labels, variant })
	}
}
