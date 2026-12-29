pub mod comparison;
pub mod load;
pub mod log;
pub mod refs;
mod repo;

pub use comparison::{Comparison, Resolved};
pub use load::DiffOpts;
pub use log::CommitInfo;
pub use refs::{RefInfo, RefKind};
pub use repo::*;
