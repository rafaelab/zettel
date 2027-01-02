//! Tests of `src/commands/add.rs` that need its private items: a child module of it, compiled with the crate.

use super::*;

#[test]
fn longValuesAreShortenedInTheTextOnly() {
	assert_eq!(_shorten(&"é".repeat(longestValue)), "é".repeat(longestValue));
	assert_eq!(_shorten(&"é".repeat(longestValue + 1)), format!("{}... (301 characters)", "é".repeat(longestValue)));
}


#[test]
fn bothFormsOfTheReportSayWhatDiffers() {
	let change = |field: &str, local: Option<&str>| FieldChange { field: field.to_owned(), local: local.map(str::to_owned), remote: "new".to_owned() };
	let plan = Plan { status: PlanStatus::Update, provider: "crossref".to_owned(), identifier: "10.1002/andp.19053221004".to_owned(), key: Some("k".to_owned()), additions: vec![change("issn", None)], replacements: vec![], differences: vec![change("pages", Some("old"))], candidates: vec![], conflicts: vec![], edits: vec![] };
	let text = _writeText(&plan, "T", false, true);
	assert!(text.contains("  + issn = new\n") && text.contains("  pages\n    library   old\n    crossref  new\n"), "{text}");

	let json: serde_json::Value = serde_json::from_str(&_writeJson(&plan, true)).unwrap();
	assert_eq!((&json["status"], &json["key"], &json["applied"]), (&"update".into(), &"k".into(), &true.into()));
	assert_eq!(json["differences"][0], serde_json::json!({"field": "pages", "local": "old", "remote": "new"}));
}


// --------------------------------------------------------------------------------------------- //
