use laravel::errors::Status;

/// Why a merge failed.
///
/// [`PdfMerger::merge`](crate::PdfMerger::merge) returns these inside a `laravel::Error`, so a
/// handler can return them with `?`, and `error.downcast_ref::<PdfMergeError>()` gets them back.
/// `input` is the input's position in the order it was added, from 0. The errors about the
/// contents of an input respond with a `422`, and a missing file with a `500`, as Laravel's own
/// `storage::NotFound` does.
#[derive(Debug, thiserror::Error, Status)]
#[non_exhaustive]
pub enum PdfMergeError {
    /// The input isn't a PDF, or is too damaged to read.
    #[error("input {input} isn't a readable PDF: {reason}")]
    #[status(422)]
    NotPdf { input: usize, reason: String },

    /// The input is encrypted, with a password or with only permissions. This version doesn't
    /// merge encrypted PDFs.
    #[error("input {input} is an encrypted PDF, which laravel-pdf-merger 0.1 doesn't merge")]
    #[status(422)]
    Encrypted { input: usize },

    /// The page range isn't one such as `1-3,5,8-`.
    #[error("input {input} has the page range `{range}`, which isn't one such as `1-3,5,8-`")]
    #[status(422)]
    InvalidPageRange { input: usize, range: String },

    /// The page range names a page past the input's last page.
    #[error("input {input} has {pages} pages, so it has no page {page}")]
    #[status(422)]
    PageOutOfRange { input: usize, page: u32, pages: u32 },

    /// No page is left to merge: there are no inputs, or the pages picked from them are none.
    #[error("there are no pages to merge")]
    #[status(422)]
    NoPages,

    /// The input's file isn't on its disk.
    #[error("`{path}` isn't on the `{disk}` disk")]
    MissingFile { disk: String, path: String },
}
