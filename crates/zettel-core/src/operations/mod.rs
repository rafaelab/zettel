//! Bibliographic operations on the model: validate, normalise, merge, search, sort, deduplicate, and key generation, and [`execute`], which offers them as one request and response protocol.
//!
//! None of them changes a value implicitly, and none removes an entry or a field without reporting it.
//! Where entries compete for one place, the caller states a conflict policy.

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
