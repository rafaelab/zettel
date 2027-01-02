//! Tests of `src/model/mod.rs` that need its private items: a child module of it, compiled with the crate.

use super::*;

#[test]
fn extensionFloatsAreReadToTheNearestDouble() {
	// Both are off by one unit in the last place without `float_roundtrip`.
	for text in ["31.245270191439438", "51.248178375505404"] {
		let read: Extensions = serde_json::from_str(&format!(r#"{{"x": {text}}}"#)).unwrap();
		assert_eq!(read["x"].as_f64(), Some(text.parse().unwrap()), "{text}");
	}
}


// --------------------------------------------------------------------------------------------- //
