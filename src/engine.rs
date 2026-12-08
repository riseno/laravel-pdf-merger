use std::collections::HashSet;

use lopdf::{Document, Object, ObjectId, dictionary};

use crate::PdfMergeError;
use crate::pages::PageSelection;

/// The attributes a page may inherit from the page tree above it.
const INHERITED: [&[u8]; 4] = [b"Resources", b"MediaBox", b"CropBox", b"Rotate"];

/// Merges the pages each input selects into one PDF, in order.
///
/// Each input's objects are renumbered past the previous input's, and its selected pages move
/// under one new page tree. The inputs' catalogs, page trees, outlines and unselected pages are
/// left out, along with everything only they used. So are their form fields, named destinations
/// and other catalog entries.
// ponytail: each input and the merged PDF are whole in memory, as lopdf parses and writes
// documents, so a merge needs a few times its inputs' size in RAM. For very large files, write
// the merged PDF incrementally to a temporary file, page by page.
pub(crate) fn merge(inputs: &[(impl AsRef<[u8]>, PageSelection)]) -> laravel::Result<Vec<u8>> {
    let mut merged = Document::with_version("1.0");
    let pages_id = merged.new_object_id();
    let mut kids: Vec<ObjectId> = Vec::new();

    for (input, (bytes, selection)) in inputs.iter().enumerate() {
        let mut document = load(input, bytes.as_ref())?;
        let numbers = selection.resolve(input, document.get_pages().len().try_into()?)?;

        inherit_page_attributes(&mut document)?;
        document.renumber_objects_with(merged.max_id + 1);
        let pages = document.get_pages();

        merged.max_id = document.max_id;
        merged.version = merged.version.max(document.version);
        merged.objects.extend(document.objects);

        for number in numbers {
            let mut page_id = pages[&number];
            // A page has one parent, so a page that's merged twice gets a copy.
            if kids.contains(&page_id) {
                let page = merged.get_object(page_id)?.clone();
                page_id = merged.add_object(page);
            }
            merged.get_dictionary_mut(page_id)?.set("Parent", pages_id);
            kids.push(page_id);
        }
    }

    if kids.is_empty() {
        return Err(PdfMergeError::NoPages.into());
    }

    merged.objects.insert(
        pages_id,
        dictionary! {
            "Type" => "Pages",
            "Count" => i64::try_from(kids.len())?,
            "Kids" => kids.into_iter().map(Object::Reference).collect::<Vec<_>>(),
        }
        .into(),
    );
    let catalog_id = merged.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    merged.trailer.set("Root", catalog_id);
    merged.prune_objects();

    let mut bytes = Vec::new();
    merged.save_to(&mut bytes)?;

    Ok(bytes)
}

fn load(input: usize, bytes: &[u8]) -> laravel::Result<Document> {
    let document = match Document::load_mem(bytes) {
        Ok(document) => document,
        Err(lopdf::Error::Decryption(_) | lopdf::Error::InvalidPassword) => {
            return Err(PdfMergeError::Encrypted { input }.into());
        }
        Err(error) => {
            let reason = error.to_string();
            return Err(PdfMergeError::NotPdf { input, reason }.into());
        }
    };

    // lopdf decrypts a PDF that has only an owner password as it loads it.
    if document.is_encrypted() || document.was_encrypted() {
        return Err(PdfMergeError::Encrypted { input }.into());
    }

    Ok(document)
}

/// Copies the attributes each page inherits onto the page, since the merged PDF gives it a new
/// parent.
fn inherit_page_attributes(document: &mut Document) -> lopdf::Result<()> {
    for page_id in document.get_pages().into_values() {
        let mut inherited: Vec<(&[u8], Object)> = Vec::new();
        let mut node = page_id;
        let mut visited = HashSet::new();

        // The page's own attributes come first, then its parent's, up to the root.
        while visited.insert(node) {
            let Ok(dictionary) = document.get_dictionary(node) else {
                break;
            };
            for key in INHERITED {
                if let Ok(value) = dictionary.get(key)
                    && !inherited.iter().any(|(found, _)| *found == key)
                {
                    inherited.push((key, value.clone()));
                }
            }
            match dictionary.get(b"Parent").and_then(Object::as_reference) {
                Ok(parent) => node = parent,
                Err(_) => break,
            }
        }

        // `set`, since lopdf's `Dictionary::extend` merges the arrays and dictionaries it replaces.
        let page = document.get_dictionary_mut(page_id)?;
        for (key, value) in inherited {
            page.set(key, value);
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::common::{A4, LETTER, encrypted_pdf, pdf, texts};
    use crate::pages::Parity;

    use super::*;

    fn all() -> PageSelection {
        PageSelection::default()
    }

    fn range(range: &str) -> PageSelection {
        PageSelection {
            range: Some(range.to_owned()),
            parity: None,
        }
    }

    fn only(parity: Parity) -> PageSelection {
        PageSelection {
            range: None,
            parity: Some(parity),
        }
    }

    #[track_caller]
    fn error(inputs: &[(Vec<u8>, PageSelection)]) -> laravel::Error {
        merge(inputs).unwrap_err()
    }

    #[test]
    fn three_files_merge_into_their_pages_in_order() {
        let merged = merge(&[
            (pdf(&["a1", "a2"]), all()),
            (pdf(&["b1"]), all()),
            (pdf(&["c1", "c2", "c3"]), all()),
        ])
        .unwrap();

        assert_eq!(texts(&merged), ["a1", "a2", "b1", "c1", "c2", "c3"]);
    }

    #[test]
    fn the_merged_page_tree_is_whole() {
        let merged = merge(&[(pdf(&["a1", "a2"]), all()), (pdf(&["b1"]), all())]).unwrap();
        let sizes = [&LETTER, &A4, &LETTER];
        let document = Document::load_mem(&merged).unwrap();
        let root = document.catalog().unwrap().get(b"Pages").unwrap();
        let root_id = root.as_reference().unwrap();
        let tree = document.get_dictionary(root_id).unwrap();

        assert_eq!(tree.get(b"Count").unwrap().as_i64().unwrap(), 3);
        assert!(!document.catalog().unwrap().has(b"Outlines"));
        for (page_id, size) in document.get_pages().into_values().zip(sizes) {
            let page = document.get_dictionary(page_id).unwrap();
            let font = page
                .get_deref(b"Resources", &document)
                .and_then(Object::as_dict)
                .and_then(|resources| resources.get_deref(b"Font", &document))
                .and_then(Object::as_dict)
                .and_then(|fonts| fonts.get_deref(b"F1", &document))
                .and_then(Object::as_dict)
                .unwrap();

            assert_eq!(
                page.get(b"Parent").unwrap().as_reference().unwrap(),
                root_id
            );
            assert_eq!(
                font.get(b"BaseFont").unwrap().as_name().unwrap(),
                b"Helvetica"
            );
            assert_eq!(page.get(b"MediaBox").unwrap().as_array().unwrap(), size);
        }
    }

    #[test]
    fn each_input_merges_the_pages_its_range_picks() {
        let ten: Vec<String> = (1..=10).map(|page| format!("a{page}")).collect();
        let ten: Vec<&str> = ten.iter().map(String::as_str).collect();

        let merged = merge(&[
            (pdf(&ten), range("1-3,5,8-")),
            (pdf(&["b1", "b2", "b3"]), range("3,1")),
            (pdf(&["c1", "c2"]), range("2,2")),
        ])
        .unwrap();

        assert_eq!(
            texts(&merged),
            [
                "a1", "a2", "a3", "a5", "a8", "a9", "a10", "b3", "b1", "c2", "c2"
            ]
        );
    }

    #[test]
    fn odd_and_even_pages_merge_on_their_own() {
        let merged = merge(&[
            (pdf(&["a1", "a2", "a3"]), only(Parity::Odd)),
            (pdf(&["b1", "b2", "b3"]), only(Parity::Even)),
        ])
        .unwrap();

        assert_eq!(texts(&merged), ["a1", "a3", "b2"]);
    }

    #[test]
    fn a_range_past_the_last_page_fails() {
        let error = error(&[
            (pdf(&["a1"]), all()),
            (pdf(&["b1", "b2", "b3"]), range("2-4")),
        ]);

        assert!(matches!(
            error.downcast_ref(),
            Some(PdfMergeError::PageOutOfRange {
                input: 1,
                page: 4,
                pages: 3
            })
        ));
    }

    #[test]
    fn an_input_that_isnt_a_pdf_fails() {
        for bytes in [&b"name,total\nTaylor,42\n"[..], b"", b"%PDF-1.7\ntruncated"] {
            let error = error(&[(pdf(&["a1"]), all()), (bytes.to_vec(), all())]);

            assert!(
                matches!(
                    error.downcast_ref(),
                    Some(PdfMergeError::NotPdf { input: 1, .. })
                ),
                "{bytes:?}: {error}"
            );
        }
    }

    #[test]
    fn an_encrypted_input_fails() {
        for password in ["secret", ""] {
            let error = error(&[(encrypted_pdf(&["a1"], password), all())]);

            assert!(
                matches!(
                    error.downcast_ref(),
                    Some(PdfMergeError::Encrypted { input: 0 })
                ),
                "{password:?}: {error}"
            );
        }
    }

    #[test]
    fn a_merge_without_pages_fails() {
        for inputs in [vec![], vec![(pdf(&["a1"]), only(Parity::Even))]] {
            assert!(matches!(
                error(&inputs).downcast_ref(),
                Some(PdfMergeError::NoPages)
            ));
        }
    }
}
