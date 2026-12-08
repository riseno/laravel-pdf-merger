use laravel::http::UploadedFile;
use laravel::storage::{self, Bytes, NotFound};
use laravel::task;

use crate::pages::{PageSelection, Parity};
use crate::{MergedPdf, PdfMergeError, engine};

/// The largest file read from a disk. Laravel's own `storage::get` stops at 8 MiB.
const MAX_FILE_BYTES: u64 = 128 * 1024 * 1024;

/// Merges PDFs from storage disks, uploads and bytes into one PDF, in the order they're added.
///
/// Every page of an input is merged, unless [`pages`](Self::pages), [`odd`](Self::odd) or
/// [`even`](Self::even) picks some. Those apply to the input added last.
///
/// ```no_run
/// use laravel::http::Download;
/// use laravel_pdf_merger::PdfMerger;
///
/// # async fn invoice_pdf() -> Vec<u8> { Vec::new() }
/// async fn statement() -> laravel::Result<Download> {
///     let merged = PdfMerger::new()
///         .add_disk("invoices", "2026/12/a.pdf")
///         .pages("1-2")
///         .add_bytes(invoice_pdf().await)
///         .merge()
///         .await?;
///
///     merged.save("local", "statements/2026-12.pdf").await?;
///
///     Ok(merged.download("Statement.pdf"))
/// }
/// ```
#[derive(Debug, Default)]
#[must_use = "a merger does nothing until `merge` is awaited"]
pub struct PdfMerger {
    inputs: Vec<Input>,
}

#[derive(Debug)]
struct Input {
    source: Source,
    pages: PageSelection,
}

#[derive(Debug)]
enum Source {
    Disk { disk: String, path: String },
    Upload(UploadedFile),
    Bytes(Bytes),
}

impl PdfMerger {
    /// A merger without inputs.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds the PDF at `path` on the storage disk named `disk`, such as `local`, `s3` or one of
    /// your own. The file is read when the merge runs, and may be up to 128 MiB.
    pub fn add_disk(self, disk: impl Into<String>, path: impl Into<String>) -> Self {
        self.add(Source::Disk {
            disk: disk.into(),
            path: path.into(),
        })
    }

    /// Adds an uploaded PDF, such as an `UploadedFile` field of a validated form.
    pub fn add_upload(self, file: UploadedFile) -> Self {
        self.add(Source::Upload(file))
    }

    /// Adds a PDF that's already in memory, such as one your application generated.
    pub fn add_bytes(self, bytes: impl Into<Bytes>) -> Self {
        self.add(Source::Bytes(bytes.into()))
    }

    /// Merges only these pages of the input added last, in this order. Pages count from 1, and
    /// the range is a list such as `1-3,5,8-`, where `8-` runs to the last page. A page may be
    /// listed twice.
    ///
    /// # Panics
    ///
    /// Panics when no input has been added yet.
    #[track_caller]
    pub fn pages(mut self, range: impl Into<String>) -> Self {
        self.last_pages().range = Some(range.into());
        self
    }

    /// Merges only the odd-numbered pages of the input added last, of those that
    /// [`pages`](Self::pages) picks.
    ///
    /// # Panics
    ///
    /// Panics when no input has been added yet.
    #[track_caller]
    pub fn odd(mut self) -> Self {
        self.last_pages().parity = Some(Parity::Odd);
        self
    }

    /// Merges only the even-numbered pages of the input added last, of those that
    /// [`pages`](Self::pages) picks.
    ///
    /// # Panics
    ///
    /// Panics when no input has been added yet.
    #[track_caller]
    pub fn even(mut self) -> Self {
        self.last_pages().parity = Some(Parity::Even);
        self
    }

    /// Reads the inputs and merges their pages. The merge itself runs on Tokio's blocking pool,
    /// so it doesn't hold up other requests.
    ///
    /// # Errors
    ///
    /// Fails with a [`PdfMergeError`] when an input isn't a PDF, is encrypted, or doesn't have the
    /// pages its range names, when a disk has no file at the input's path, or when no pages are
    /// picked. Fails with Laravel's storage errors when a disk isn't configured, a path is
    /// invalid, or a file is over 128 MiB.
    ///
    /// # Panics
    ///
    /// Panics outside an application context.
    pub async fn merge(self) -> laravel::Result<MergedPdf> {
        let mut inputs = Vec::with_capacity(self.inputs.len());
        for input in self.inputs {
            inputs.push((input.source.read().await?, input.pages));
        }

        let bytes = task::spawn_blocking(move || engine::merge(&inputs)).await??;

        Ok(MergedPdf(bytes.into()))
    }

    fn add(mut self, source: Source) -> Self {
        self.inputs.push(Input {
            source,
            pages: PageSelection::default(),
        });
        self
    }

    #[track_caller]
    fn last_pages(&mut self) -> &mut PageSelection {
        &mut self
            .inputs
            .last_mut()
            .expect("add an input before choosing its pages")
            .pages
    }
}

impl Source {
    async fn read(self) -> laravel::Result<Bytes> {
        match self {
            Self::Disk { disk, path } => {
                match storage::disk(&disk)?
                    .get_with_limit(&path, MAX_FILE_BYTES)
                    .await
                {
                    Err(error) if error.is::<NotFound>() => {
                        Err(PdfMergeError::MissingFile { disk, path }.into())
                    }
                    result => result,
                }
            }
            Self::Upload(file) => Ok(file.bytes().await?.into()),
            Self::Bytes(bytes) => Ok(bytes),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_choices_apply_to_the_input_added_last() {
        let merger = PdfMerger::new()
            .add_bytes("a")
            .pages("2-")
            .odd()
            .add_bytes("b")
            .even();

        let [a, b] = &merger.inputs[..] else {
            panic!("two inputs");
        };
        assert_eq!(a.pages.range.as_deref(), Some("2-"));
        assert_eq!(a.pages.parity, Some(Parity::Odd));
        assert_eq!(b.pages.range, None);
        assert_eq!(b.pages.parity, Some(Parity::Even));
    }

    #[test]
    #[should_panic(expected = "add an input before choosing its pages")]
    fn pages_need_an_input() {
        let _ = PdfMerger::new().pages("1");
    }
}
