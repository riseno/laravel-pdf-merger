use laravel::http::{Download, HeaderValue, IntoResponse, Response, header};
use laravel::storage::{self, Bytes};

/// A merged PDF, in memory, from [`PdfMerger::merge`](crate::PdfMerger::merge).
#[derive(Debug, Clone)]
pub struct MergedPdf(pub(crate) Bytes);

impl MergedPdf {
    /// The PDF's bytes.
    pub fn bytes(&self) -> &[u8] {
        &self.0
    }

    /// The PDF's bytes, without copying them.
    pub fn into_bytes(self) -> Bytes {
        self.0
    }

    /// Writes the PDF to `path` on the storage disk named `disk`, replacing any file there.
    ///
    /// # Errors
    ///
    /// Fails when the disk isn't configured, the path is invalid, or the write fails.
    ///
    /// # Panics
    ///
    /// On a local disk, panics outside an application context.
    pub async fn save(&self, disk: &str, path: &str) -> laravel::Result<()> {
        storage::disk(disk)?.put(path, self.0.clone()).await
    }

    /// A response that downloads the PDF as `name`. The `Content-Disposition` is an
    /// `attachment` whose file name is safe to send, whatever `name` holds.
    pub fn download(self, name: impl Into<String>) -> Download {
        Download::new(name, self.0).content_type("application/pdf")
    }

    /// A response that shows the PDF in the browser, and names it `name` should the user save it.
    pub fn inline(self, name: impl Into<String>) -> Response {
        let mut response = self.download(name).into_response();
        let headers = response.headers_mut();

        // Laravel's downloads are attachments, with the file name an inline PDF needs too.
        let inline = headers
            .get(header::CONTENT_DISPOSITION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("attachment"))
            .and_then(|rest| HeaderValue::try_from(format!("inline{rest}")).ok());
        if let Some(inline) = inline {
            headers.insert(header::CONTENT_DISPOSITION, inline);
        }

        response
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn merged() -> MergedPdf {
        MergedPdf(Bytes::from_static(b"%PDF-1.7"))
    }

    fn headers(response: impl IntoResponse) -> [String; 2] {
        let response = response.into_response();

        [header::CONTENT_TYPE, header::CONTENT_DISPOSITION]
            .map(|name| response.headers()[name].to_str().unwrap().to_owned())
    }

    #[test]
    fn a_download_is_an_attachment() {
        assert_eq!(
            headers(merged().download("merged.pdf")),
            ["application/pdf", r#"attachment; filename="merged.pdf""#]
        );
    }

    #[test]
    fn an_inline_pdf_shows_in_the_browser() {
        assert_eq!(
            headers(merged().inline("merged.pdf")),
            ["application/pdf", r#"inline; filename="merged.pdf""#]
        );
    }

    #[test]
    fn the_file_name_is_safe_to_send() {
        assert_eq!(
            headers(merged().inline("../Résumé \"final\"\r\n")),
            [
                "application/pdf",
                r#"inline; filename=".._Resume _final_"; filename*=UTF-8''..%2FR%C3%A9sum%C3%A9%20%22final%22%0D%0A"#
            ]
        );
    }
}
