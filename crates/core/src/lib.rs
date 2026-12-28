//! OfflineGloss core: domain types, dictionaries, lookup, user data and settings.
//!
//! This crate has no UI, HTTP or inference dependencies (constitution principle II).

pub mod api;
pub mod backend;
pub mod cancel;
pub mod dict;
pub mod error;
pub mod lang;
pub mod llm;
pub mod normalize;
pub mod paths;
pub mod phrase;
pub mod settings;
pub mod structure;
pub mod sysmem;
pub mod userdata;
pub mod write;

#[cfg(feature = "test-util")]
pub mod test_util;

pub use error::{CoreError, Result};
