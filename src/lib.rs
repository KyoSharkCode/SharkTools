//! SharkTools: the library of the Shark applications. This crate holds
//! everything that does not draw: the catalogue, looking for versions,
//! downloading and installing. The interface lives in the executable.

pub mod autostart;
pub mod catalog;
pub mod i18n;
pub mod installed;
pub mod library;
pub mod net;
pub mod notes;
pub mod releases;
pub mod settings;
pub mod version;
