# laravel-pdf-merger API

Every public item, in brief. The [README](../README.md) shows them in use, and [docs.rs](https://docs.rs/laravel-pdf-merger) has the rustdoc.

- [PdfMerger](#pdfmerger)
- [Page ranges](#page-ranges)
- [MergedPdf](#mergedpdf)
- [Errors](#errors)
- [How the merge works](#how-the-merge-works)

## PdfMerger

Merges PDFs into one, in the order they're added. It's `Debug` and `Default`, and does nothing until `merge` is awaited.

| Method | Does |
| --- | --- |
| `new() -> Self` | A merger without inputs |
| `add_disk(disk: impl Into<String>, path: impl Into<String>) -> Self` | Adds the file at `path` on the storage disk named `disk`. It's read when the merge runs, and may be up to 128 MiB |
| `add_upload(file: UploadedFile) -> Self` | Adds an uploaded file |
| `add_bytes(bytes: impl Into<Bytes>) -> Self` | Adds a PDF in memory, such as a `Vec<u8>`, `Bytes` or `&'static [u8]` |
| `pages(range: impl Into<String>) -> Self` | Merges only these pages of the input added last, in this order. See [Page ranges](#page-ranges) |
| `odd() -> Self`, `even() -> Self` | Merges only the odd or even pages of the input added last, of those `pages` picks |
| `async merge(self) -> laravel::Result<MergedPdf>` | Reads the inputs one by one, then merges them on Tokio's blocking pool |

- `pages`, `odd` and `even` panic when no input has been added yet: "add an input before choosing its pages". A second call replaces the first.
- `merge` fails with a [`PdfMergeError`](#errors) or a Laravel storage error, and panics outside an application context.

## Page ranges

| Range | Merges |
| --- | --- |
| `4` | Page 4 |
| `1-3` | Pages 1 to 3 |
| `8-` | Page 8 to the last page |
| `1-3,5,8-` | Each part, in the order listed. A page may be listed twice, and is then merged twice |

- Pages count from 1. Spaces around the numbers are ignored, as in `" 9 - , 2 "`.
- `InvalidPageRange`: an empty range or part, a page `0`, anything but digits, a span that runs backwards (`3-1`), has no start (`-3`), or has more than one `-` (`1--2`, `1-2-3`).
- `PageOutOfRange`: a page past the input's last page, including the start of an open-ended span (`11-` on 10 pages).
- `odd()` and `even()` filter by page number after the range: on 5 pages, `pages("2-").even()` merges pages 2 and 4.

## MergedPdf

The merged PDF, in memory. It's `Debug` and `Clone`, and a clone shares the bytes.

| Method | Gives |
| --- | --- |
| `bytes(&self) -> &[u8]` | The PDF's bytes |
| `into_bytes(self) -> Bytes` | The PDF's bytes, without copying them |
| `async save(&self, disk: &str, path: &str) -> laravel::Result<()>` | Writes the PDF to `path` on the disk named `disk`, replacing any file there. It fails when the disk isn't configured, the path is invalid or the write fails, and on a local disk it panics outside an application context |
| `download(self, name: impl Into<String>) -> Download` | A response with `Content-Disposition: attachment` |
| `inline(self, name: impl Into<String>) -> Response` | A response with `Content-Disposition: inline`, which shows the PDF in the browser |

Both responses send `Content-Type: application/pdf`. The name goes through Laravel's `Download` encoding: `../Résumé "final"` becomes `filename=".._Resume _final_"`, with the full name in `filename*`.

## Errors

`merge` returns its errors inside a `laravel::Error`. `error.downcast_ref::<PdfMergeError>()` gets the crate's own back, and `error.status()` gives the status Laravel responds with. `PdfMergeError` is `#[non_exhaustive]`, and `input` is the input's position in the order it was added, from 0.

| Variant | When | Status | Message |
| --- | --- | --- | --- |
| `NotPdf { input, reason }` | The input isn't a PDF, or is too damaged to read | `422` | input {input} isn't a readable PDF: {reason} |
| `Encrypted { input }` | The input is encrypted, with a password or with only permissions | `422` | input {input} is an encrypted PDF, which laravel-pdf-merger 0.2 doesn't merge |
| `InvalidPageRange { input, range }` | The range isn't one such as `1-3,5,8-` | `422` | input {input} has the page range \`{range}\`, which isn't one such as \`1-3,5,8-\` |
| `PageOutOfRange { input, page, pages }` | The range names a page past the last | `422` | input {input} has {pages} pages, so it has no page {page} |
| `NoPages` | There are no inputs, or the pages picked from them are none | `422` | there are no pages to merge |
| `MissingFile { disk, path }` | The disk has no file at the path | `500`, as Laravel's `storage::NotFound` | \`{path}\` isn't on the \`{disk}\` disk |

The other failures are Laravel's own storage errors: a disk that isn't configured, an invalid path, a file over 128 MiB (`storage::TooLarge`), or a failed read.

## How the merge works

- Each input's objects are renumbered past the previous input's, and the pages it picks move under one new page tree, with the page count and each page's parent set. A page merged twice is copied, since a page has one parent.
- A page keeps its fonts, images and other resources. The resources, media box, crop box and rotation it inherited from its old page tree are copied onto it.
- The merged PDF has a new catalog with no outlines, since the inputs' bookmarks would point at pages that may not be in it. Its PDF version is the highest of the inputs'.
- Whatever only the inputs' catalogs, page trees or unpicked pages used is left out.
