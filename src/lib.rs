//! Merges PDF files in Laravel Rust.
//!
//! [`PdfMerger`] takes PDFs from any storage disk, from uploads and from bytes, such as a PDF your
//! application generated, and merges all their pages or the ones a range such as `1-3,5,8-`
//! picks. The [`MergedPdf`] it returns is saved to a disk, downloaded, or shown in the browser.
//! The merge runs in pure Rust with [lopdf](https://docs.rs/lopdf), off the async runtime, and
//! fails with a [`PdfMergeError`] for an input that isn't a PDF, is encrypted, is missing, or
//! doesn't have the pages its range names.

mod engine;
mod error;
mod merged;
mod merger;
mod pages;

#[cfg(test)]
#[path = "../tests/common/mod.rs"]
mod common;

pub use error::PdfMergeError;
pub use merged::MergedPdf;
pub use merger::PdfMerger;
