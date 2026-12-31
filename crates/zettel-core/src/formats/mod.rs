//! Readers and writers: the translation between file text and the model.
//!
//! You do not normally call anything here.
//! [`parse`](crate::parse), [`render`](crate::render), and [`detectProfile`](crate::detectProfile) at the top of the crate choose the right reader or writer from the [`Format`](crate::Format) that you give.
//!
//! There is one module per format.
//!
//! - [`bibtex`]: the most involved, because a `.bib` file holds more than the model does (text between entries, the choice of braces or quotes). Read it if you need to change a file and keep the rest as it was.
//! - [`json`]: the layouts of the JSON files.
//! - [`yaml`]: the same layouts, written as YAML.

pub mod bibtex;
pub mod json;
pub mod yaml;
mod legacy;


// --------------------------------------------------------------------------------------------- //
