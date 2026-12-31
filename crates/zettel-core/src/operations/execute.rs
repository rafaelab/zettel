//! The request and response protocol behind `zettel_execute`. Not implemented yet.

use crate::Failure;

/// A request to [`execute`].
#[derive(Debug)]
#[non_exhaustive]
pub struct Request {}

/// The result of [`execute`].
#[derive(Debug)]
#[non_exhaustive]
pub struct Response {}

/// Carries out one request.
pub fn execute(_request: &Request) -> Result<Response, Failure> {
    Err(Failure::not_implemented("execute"))
}
