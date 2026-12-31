//! TrustGate's review engine: a diff and rules in, a verdict out.
//!
//! TrustGate serves it over HTTP. A product that has to review a change by itself can use the
//! same code, so both give the same verdict.

pub mod changes;
pub mod diff;
pub mod failguard;
pub mod guard;
pub mod models;
pub mod review;
pub mod rules;
pub mod store;
