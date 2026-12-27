//! Storage and document conversion for the desktop prompter.
pub mod db;
pub mod import;
#[cfg(windows)]
mod legacy_word;
pub mod omml;
pub mod word;
