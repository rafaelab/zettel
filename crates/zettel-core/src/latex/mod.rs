//! The files that LaTeX writes: reading `.aux` and `.bbl` files, and writing a `.bbl` from bibliographies.
//! Ported from `src/texAux.jl` of Zettel.jl.
//!
//! When you compile a paper, LaTeX lists in the `.aux` file what the text cites and which bibliography files it names.
//! The `.bbl` file holds the formatted reference list that LaTeX prints.
//! BibTeX normally turns the first into the second, and this module can do that step instead.
//!
//! Nothing here touches a file.
//! You read the files and hand over their contents.
//!
//! 1. [`parseAux`] takes the text of the main `.aux` file, and a function of yours that returns the text of each file that it names with `\@input`. It returns [`AuxData`].
//! 2. [`renderBbl`] takes that data, the libraries (which you have read with [`parse`](crate::parse)), and a [`Style`]. It returns a [`Bbl`].
//! 3. [`parseBblKeys`] goes the other way round: it lists the keys that an existing `.bbl` file cites.
//!
//! Reading order: [`parseAux`], [`Style`], [`renderBbl`].
//!
//! # Limitations
//!
//! The styles are those of Zettel.jl.
//! They share one formatter and differ only in order and labels: they do not reproduce the BibTeX styles of the same names.
//!
//! Every character of a value reaches the output, escaped where TeX needs it, and each change to how a value reads is reported.
//! Commands written in a TeX field are passed through, so a macro that the document does not define, such as `\aap`, stays an error of LaTeX.

mod auxFile;
mod bbl;
mod escape;
mod style;
#[cfg(test)]
#[path = "../../tests/unit/latex.rs"]
mod tests;

pub use auxFile::{AuxData, parseAux};
pub use bbl::{Bbl, parseBblKeys, renderBbl};
pub use style::{Labels, Order, Style, Variant};


// --------------------------------------------------------------------------------------------- //
