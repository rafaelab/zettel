//! The parts of the `zettel` command-line interface: a thin layer over `zettel_core`.
//!
//! The program itself is `main.rs`.
//! This library exists so that the tests in `tests/` can run a command in the same process, for example with saved responses in place of the network.
//! It is not a stable interface: use `zettel_core` in programs of your own.
//!
//! Diagnostics go to standard error, results to standard output or to the files named with `-o`, and the exit status is documented in `zettel --help`.

pub mod cli;
pub mod commands;
pub mod diagnostics;
pub mod exit;
mod files;

#[cfg(feature = "fetch")]
pub mod transport;


// --------------------------------------------------------------------------------------------- //
