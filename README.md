# laravel-pdf-merger

Merges PDF files from storage disks, uploads and bytes in [Laravel Rust](https://laravel.com/rust).

## Why

- It's the counterpart of [webklex/laravel-pdfmerger](https://github.com/Webklex/laravel-pdfmerger) for PHP: it reads PDFs from Laravel's disks and uploads, and answers with Laravel's own responses.
- It's pure Rust, with [lopdf](https://crates.io/crates/lopdf), so there are no system binaries to install.
- The merge runs on Tokio's blocking pool, so it doesn't hold up other requests.

## Requirements

Rust 1.99 or newer and `laravel-rust` 0.7.0. For `laravel-rust` 0.5, use `laravel-pdf-merger = "0.4"`; for 0.4, use `laravel-pdf-merger = "0.3"`; for 0.3, use `"0.2"`; for 0.2, use `"0.1"`.

## Install

```toml
laravel-pdf-merger = "0.5"
```

There's no provider to register.

## At a glance

```rust
use laravel_pdf_merger::{PdfMergeError, PdfMerger};

// Inputs, merged in the order they're added.
let merged = PdfMerger::new()
    .add_disk("invoices", "2026/12/a.pdf") // a file on any storage disk
    .pages("1-3,5,8-")                     // only these pages of the input added last
    .add_upload(file)                      // an UploadedFile
    .odd()                                 // or .even()
    .add_bytes(cover_letter_pdf())         // a PDF in memory
    .merge()
    .await?;

// The merged PDF.
merged.save("s3", "statements/2026-12.pdf").await?;
merged.download("Statement December 2026.pdf") // a Download, as an attachment
merged.inline("Statement December 2026.pdf")   // a Response that shows it in the browser
merged.bytes()                                 // or into_bytes()

// The crate's errors, inside the laravel::Error that `merge` returns.
if let Some(PdfMergeError::PageOutOfRange { page, .. }) = error.downcast_ref() { /* ... */ }
```

Every method, page range rule and error is in [docs/api.md](docs/api.md), and on [docs.rs](https://docs.rs/laravel-pdf-merger).

## Contents

- [Merging PDFs](#merging-pdfs)
- [Merging uploads](#merging-uploads)
- [Picking pages](#picking-pages)
- [Saving and sending the result](#saving-and-sending-the-result)
- [Handling errors](#handling-errors)
- [Limits](#limits)
- [Testing the crate](#testing-the-crate)
- [License](#license)

## Merging PDFs

Add each PDF in the order its pages should come, then await `merge`:

```rust
use laravel::http::Download;
use laravel_pdf_merger::PdfMerger;

async fn statement() -> laravel::Result<Download> {
    let merged = PdfMerger::new()
        .add_disk("invoices", "2026/12/a.pdf")
        .pages("1-2")
        .add_bytes(cover_letter_pdf())
        .merge()
        .await?;

    Ok(merged.download("Statement December 2026.pdf"))
}
```

- `add_disk(disk, path)` takes a file on any configured disk, such as `local`, `public`, `s3` or one of your own. Faked disks work too. The file is read when the merge runs.
- `add_upload(file)` takes an `UploadedFile`.
- `add_bytes(bytes)` takes a PDF in memory, such as one your application generated, as a `Vec<u8>`, `Bytes` or `&'static [u8]`.

## Merging uploads

A form that takes several PDFs merges them in the order the user chose them:

```rust
use laravel::http::{Download, UploadedFile};
use laravel::prelude::*;
use laravel_pdf_merger::PdfMerger;

#[laravel::input]
#[validate(authenticated)]
pub struct MergeForm {
    #[validate(required, mimes("pdf"), max_kilobytes(10240))]
    files: Vec<UploadedFile>,
}

pub async fn merge(Valid(form): Valid<MergeForm>) -> laravel::Result<Download> {
    let merged = form
        .files
        .into_iter()
        .fold(PdfMerger::new(), PdfMerger::add_upload)
        .merge()
        .await?;

    Ok(merged.download("merged.pdf"))
}
```

## Picking pages

Every page of an input is merged unless you pick some. `pages`, `odd` and `even` apply to the input added last:

```rust
let merged = PdfMerger::new()
    .add_disk("invoices", "2026/12/a.pdf")
    .pages("1-3,5,8-")
    .add_disk("invoices", "2026/12/b.pdf")
    .even()
    .merge()
    .await?;
```

- `pages("1-3,5,8-")` merges pages 1 to 3, 5, and 8 to the last page, in that order. Pages count from 1, and a page may be listed twice.
- `odd()` and `even()` keep the odd or even pages, of all pages or of those `pages` picks.
- A page past the last fails with `PageOutOfRange`, and a range such as `0`, `3-1` or `a` with `InvalidPageRange`. Calling one of the three before adding an input panics.

## Saving and sending the result

`merge` returns a `MergedPdf`, which you save to a disk, return as a response, or read as bytes:

```rust
merged.save("s3", "statements/2026-12.pdf").await?;

Ok(merged.inline("Statement December 2026.pdf"))
```

- `save(disk, path)` replaces any file at the path.
- `download(name)` is a `Download`, with `Content-Disposition: attachment`. `inline(name)` is a `Response` that shows the PDF in the browser, with `Content-Disposition: inline`. Both send `Content-Type: application/pdf`.
- The name goes through Laravel's own `Content-Disposition` encoding, so quotes, slashes and control characters can't escape the header, and `Résumé.pdf` keeps its accents in `filename*`.
- `bytes()` borrows the PDF's bytes, and `into_bytes()` returns them without copying.

## Handling errors

`merge` returns a `laravel::Result`, so a handler returns its error with `?`, and the crate's own errors come back with `downcast_ref`:

```rust
use laravel_pdf_merger::PdfMergeError;

if let Some(PdfMergeError::PageOutOfRange { input, page, pages }) = error.downcast_ref() {
    // `input` is the input's position, from 0.
}
```

- An input that isn't a PDF, is encrypted, or doesn't have the pages its range names fails with a `422`, and so does a merge with no pages.
- A file missing from its disk fails with `MissingFile`, a `500`, as Laravel's `storage::NotFound` does.
- A disk that isn't configured, an invalid path, a file over the [size limit](#limits) or a failed read fails with Laravel's own storage error.

The [errors table](docs/api.md#errors) lists every variant, its fields and its message.

## Limits

- **Memory.** Each input, lopdf's parsed copy of it and the merged PDF are all in memory, so a merge needs a few times its inputs' size in RAM. It suits invoices, statements and reports, not scans of hundreds of megabytes. A file on a disk may be up to 128 MiB, and uploads are capped by Laravel's [`LimitUploads`](https://laravel.com/rust/docs/middleware#body-size), 16 MB by default.
- **Not supported yet:**
  - encrypted PDFs, including those that open without a password but restrict printing or copying;
  - carrying over outlines (bookmarks), form fields (`AcroForm`), named destinations, attachments, tagged-PDF structure and the inputs' other catalog entries. A link to a page that isn't in the merged PDF goes nowhere;
  - rotating or scaling pages. Each page keeps its own size and orientation.

## Testing the crate

The unit tests sit next to the code they test, and run on PDFs that lopdf generates with distinct text on each page, so the page order can be checked. `tests/merger.rs` merges inside an application: files on fake disks, a missing file, and uploads posted through Laravel's test client.

## License

MIT. See [LICENSE](LICENSE).
