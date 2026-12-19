#![allow(
    clippy::disallowed_types,
    clippy::disallowed_methods,
    reason = "runs tests, not the app"
)]
pub mod emacs;
mod path;
pub mod random;
#[cfg(unix)]
mod read_only;
mod rng;
mod run;
mod skip;
mod sources;
mod steps;

pub use path::{as_written, under};
#[cfg(unix)]
pub use read_only::{ReadOnly, read_only};
pub use rng::{Rng, cases};
pub use run::{Check, Each, run, shrink};
pub use skip::skipped;
pub use sources::{
    Input, corpus_roots, fixed, notes, random_documents, random_documents_from, root, seeds,
};
pub use steps::{Machine, Rule, Transition};
