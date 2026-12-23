//! Manager contracts and transaction coordination. Platform and archive adapters are separate.
pub mod archive;
pub mod contracts;
pub mod journal;
pub mod live;
pub mod local_packages;
pub mod planning;
pub mod platform;
pub mod preferences;
pub mod providers;
pub mod releases;
pub mod transaction;
pub mod validation;
