# laravel-pdf-merger

PDF merging for [Laravel Rust](https://laravel.com/rust), the counterpart of [webklex/laravel-pdfmerger](https://github.com/Webklex/laravel-pdfmerger) for PHP. It merges PDFs from any [storage disk](https://laravel.com/rust/docs/filesystem), from [uploaded files](https://laravel.com/rust/docs/requests#files), and from bytes, such as a PDF your application generated, then saves the result to a disk or sends it as a download or an inline response. The merge runs in pure Rust with [lopdf](https://crates.io/crates/lopdf), with no system binaries, on Tokio's blocking pool so it doesn't hold up other requests.

Requires Rust 1.99 or newer and `laravel-rust` 0.2.0. The crate isn't on crates.io yet, so add it from git:

```toml
laravel-pdf-merger = { git = "https://github.com/riseno/laravel-pdf-merger" }
```

There's no provider to register.

## Merging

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

    merged.save("s3", "statements/2026-12.pdf").await?;

    Ok(merged.download("Statement December 2026.pdf"))
}
```

The pages are merged in the order the inputs are added:

| Method | Adds |
| --- | --- |
| `add_disk(disk, path)` | The file at `path` on any configured disk, such as `local`, `public`, `s3` or one of your own. Faked disks work too |
| `add_upload(file)` | An `UploadedFile`, such as a field of a [validated form](https://laravel.com/rust/docs/validation#files) |
| `add_bytes(bytes)` | A PDF in memory, as a `Vec<u8>`, `Bytes`, or `&'static [u8]` |

A form that takes several PDFs adds them in the order the user chose them:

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

## Pages

Every page of an input is merged unless you pick some. These methods apply to the input added last:

| Method | Merges |
| --- | --- |
| `pages("4")` | Page 4 |
| `pages("1-3,5,8-")` | Pages 1 to 3, 5, and 8 to the last page, in that order. A page may be listed twice |
| `odd()`, `even()` | The odd or even pages, of all pages or of those `pages` picks |

Pages count from 1. A range that names a page past the last fails with `PdfMergeError::PageOutOfRange`, and one that isn't a range, such as `0`, `3-1` or `a`, with `PdfMergeError::InvalidPageRange`.

## The merged PDF

`merge` returns a `MergedPdf`:

| Method | Gives |
| --- | --- |
| `bytes()`, `into_bytes()` | The PDF's bytes |
| `save(disk, path)` | Writes the PDF to a disk, replacing any file there |
| `download(name)` | A `Download` response, `Content-Disposition: attachment` |
| `inline(name)` | A `Response` that shows the PDF in the browser, `Content-Disposition: inline` |

Both responses send `Content-Type: application/pdf`. The file name goes through Laravel's own `Content-Disposition` encoding, as `Download` and `storage::download` do: quotes, slashes and control characters can't escape the header, and a name such as `Résumé.pdf` keeps its accents in `filename*`.

## The merge

Each input's objects are renumbered past the previous input's, and the pages it picks move under one new page tree, with the page count and each page's parent set. A page keeps its fonts, images and other resources, and the resources, size and rotation it inherited from its old page tree are copied onto it. The merged PDF has a new catalog and no outlines: the inputs' bookmarks would point at pages that may not be in it. Whatever only the inputs' catalogs or unpicked pages used is left out.

## Errors

`merge` returns a `laravel::Result`, so a handler can return its error with `?`. The crate's own errors are a `PdfMergeError`, which `error.downcast_ref::<PdfMergeError>()` gets back. `input` is the input's position, from 0:

| Error | When | Status |
| --- | --- | --- |
| `NotPdf { input, reason }` | The input isn't a PDF, or is too damaged to read | `422` |
| `Encrypted { input }` | The input is encrypted, with a password or with only permissions | `422` |
| `InvalidPageRange { input, range }` | The range isn't one such as `1-3,5,8-` | `422` |
| `PageOutOfRange { input, page, pages }` | The range names a page past the last | `422` |
| `NoPages` | There are no inputs, or no pages were picked | `422` |
| `MissingFile { disk, path }` | The disk has no file at the path | `500`, as Laravel's `storage::NotFound` |

A disk that isn't configured, an invalid path or a failed read fails with Laravel's own storage error.

## Limits

- Everything happens in memory: each input, lopdf's parsed copy of it, and the merged PDF. A merge needs a few times its inputs' size in RAM, so it suits invoices, statements and reports, not scans of hundreds of megabytes. A file read from a disk may be up to 128 MiB, and uploads are capped by Laravel's [`LimitUploads`](https://laravel.com/rust/docs/middleware#body-size), 16 MB by default.
- Encrypted and password-protected PDFs aren't supported in 0.1, including those that open without a password but restrict printing or copying.
- Outlines (bookmarks), form fields (`AcroForm`), named destinations, attachments, tagged-PDF structure and other entries of the inputs' catalogs aren't carried over. A link to a page that isn't in the merged PDF goes nowhere.
- Each page keeps its own size and orientation. There's no option to rotate or scale pages yet.

## Testing

The unit tests sit next to the code they test: page ranges, the builder, the responses' headers, and the merge itself, on PDFs that lopdf generates with distinct text on each page so the page order can be checked. They cover three files merged in order, ranges including an open-ended `8-`, odd and even pages, a range past the last page, input that isn't a PDF, encrypted input, and a merged page tree that parses back with lopdf with each page's own or inherited size and fonts. `tests/merger.rs` runs inside an application: it merges files on a fake disk and saves to another, fails on a missing file, and posts two uploads through Laravel's test client to get the merged download, and a damaged one to get a `422`.

## License

MIT. See [LICENSE](LICENSE).
