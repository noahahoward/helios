//! Model files: which ones Helios recommends, which are on this computer, what is in them and whether they fit into memory.
#![forbid(unsafe_code)]
pub mod catalog;
pub mod download;
pub mod gguf;
pub mod library;
pub mod memory;
pub mod outside;
pub mod search;

pub use catalog::{Entry, ModelFile, Role};
pub use download::{CagedFetch, Fetch, Progress};
pub use gguf::Header;
pub use library::{Installed, Library};
pub use memory::{Fit, Plan};
pub use outside::Outside;
pub use search::Search;
