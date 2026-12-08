//! The merger inside an application: files on fake disks, and uploads through the test client.

mod common;

use laravel::http::client::Attachment;
use laravel::http::{Download, UploadedFile};
use laravel::storage;
use laravel::testing::prelude::*;
use laravel_pdf_merger::{PdfMergeError, PdfMerger};

use common::{pdf, texts};

#[laravel::input]
#[validate(anyone)]
struct MergeUploads {
    #[validate(required, mimes("pdf"))]
    files: Vec<UploadedFile>,
}

async fn merge_uploads(Valid(form): Valid<MergeUploads>) -> laravel::Result<Download> {
    let merged = form
        .files
        .into_iter()
        .fold(PdfMerger::new(), PdfMerger::add_upload)
        .merge()
        .await?;

    Ok(merged.download("merged.pdf"))
}

fn app() -> Application {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.post("/merge", merge_uploads);
            });
        })
        .create()
}

#[laravel::test(app = app)]
async fn files_on_a_disk_merge_and_save_to_another_disk() -> laravel::Result<()> {
    let invoices = storage::fake("local")?;
    let statements = storage::fake("public")?;
    invoices
        .put("2026/12/a.pdf", pdf(&["a1", "a2", "a3"]))
        .await?;
    invoices.put("2026/12/b.pdf", pdf(&["b1"])).await?;

    PdfMerger::new()
        .add_disk("local", "2026/12/a.pdf")
        .pages("2-")
        .add_disk("local", "2026/12/b.pdf")
        .merge()
        .await?
        .save("public", "statements/2026-12.pdf")
        .await?;

    let saved = statements.get("statements/2026-12.pdf").await?;
    assert_eq!(texts(&saved), ["a2", "a3", "b1"]);

    Ok(())
}

#[laravel::test(app = app)]
async fn a_file_missing_from_its_disk_fails() -> laravel::Result<()> {
    storage::fake("local")?;

    let error = PdfMerger::new()
        .add_disk("local", "2026/12/missing.pdf")
        .merge()
        .await
        .unwrap_err();

    assert!(matches!(
        error.downcast_ref(),
        Some(PdfMergeError::MissingFile { disk, path })
            if disk == "local" && path == "2026/12/missing.pdf"
    ));
    assert_eq!(error.status(), 500);

    Ok(())
}

#[laravel::test(app = app)]
async fn uploaded_pdfs_merge_into_a_download(app: Application) -> laravel::Result<()> {
    let (a, b) = (pdf(&["a1", "a2"]), pdf(&["b1"]));

    let response = app
        .post("/merge")
        .attach("files[]", Attachment::from_data(a.clone(), "a.pdf"))
        .attach("files[]", Attachment::from_data(b.clone(), "b.pdf"))
        .await;

    response
        .assert_ok()
        .assert_header("content-type", "application/pdf")
        .assert_header(
            "content-disposition",
            r#"attachment; filename="merged.pdf""#,
        );

    // The test client only reads a body as text, so the download is checked against the same
    // merge made directly.
    let merged = PdfMerger::new().add_bytes(a).add_bytes(b).merge().await?;
    assert_eq!(texts(merged.bytes()), ["a1", "a2", "b1"]);
    assert_eq!(response.text(), String::from_utf8_lossy(merged.bytes()));

    Ok(())
}

#[laravel::test(app = app)]
async fn a_damaged_upload_is_unprocessable(app: Application) {
    app.post("/merge")
        .attach("files[]", Attachment::from_data(pdf(&["a1"]), "a.pdf"))
        .attach(
            "files[]",
            Attachment::from_data(&b"%PDF-1.7\ndamaged"[..], "b.pdf"),
        )
        .await
        .assert_status(422);
}
