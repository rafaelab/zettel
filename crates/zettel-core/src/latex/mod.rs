//! LaTeX auxiliary files, ported from `src/texAux.jl` of Zettel.jl: reading `.aux` and `.bbl` files and writing a `.bbl` from bibliographies.
//!
//! Nothing here touches a file.
//! [`parseAux`] takes the text of the main `.aux` file and a resolver for the files that it names with `\@input`; [`renderBbl`] takes the parsed data and the libraries, which the caller has read and parsed.
//!
//! The styles are those of Zettel.jl.
//! They share one formatter and differ only in order and labels: they do not reproduce the BibTeX styles of the same names.
//!
//! Every character of a value reaches the output, escaped where TeX needs it, and each change to how a value reads is reported.
//! Commands written in a TeX field are passed through, so a macro that the document does not define, such as `\aap`, stays an error of LaTeX.

mod aux;
mod bbl;
mod escape;
mod style;
#[cfg(test)]
mod tests;

pub use aux::{AuxData, parseAux};
pub use bbl::{Bbl, parseBblKeys, renderBbl};
pub use style::{Labels, Order, Style, Variant};


// --------------------------------------------------------------------------------------------- //
