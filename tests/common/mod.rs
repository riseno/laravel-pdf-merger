//! Small PDFs made with lopdf, one line of text per page, and the text read back. The crate's unit
//! tests use these too.

#![allow(dead_code, reason = "each test file uses some of these")]

use lopdf::content::{Content, Operation};
use lopdf::{
    Document, EncryptionState, EncryptionVersion, Object, Permissions, Stream, dictionary,
};

pub const LETTER: [Object; 4] = [
    Object::Integer(0),
    Object::Integer(0),
    Object::Integer(612),
    Object::Integer(792),
];
pub const A4: [Object; 4] = [
    Object::Integer(0),
    Object::Integer(0),
    Object::Integer(595),
    Object::Integer(842),
];

/// A PDF with a page for each text, which shows the text in Helvetica.
pub fn pdf(texts: &[&str]) -> Vec<u8> {
    save(document(texts))
}

/// The same PDF, encrypted with `user_password`. An empty password encrypts it with only an
/// owner password, so it opens without one.
pub fn encrypted_pdf(texts: &[&str], user_password: &str) -> Vec<u8> {
    let mut document = document(texts);
    document.trailer.set(
        "ID",
        vec![
            Object::string_literal("laravel-pdf-merger"),
            Object::string_literal("laravel-pdf-merger"),
        ],
    );
    let state = EncryptionState::try_from(EncryptionVersion::V2 {
        document: &document,
        owner_password: "owner",
        user_password,
        key_length: 128,
        permissions: Permissions::PRINTABLE,
    })
    .unwrap();
    document.encrypt(&state).unwrap();

    save(document)
}

/// The text on each page of a PDF, in page order.
#[track_caller]
pub fn texts(pdf: &[u8]) -> Vec<String> {
    let document = Document::load_mem(pdf).expect("the merged PDF parses");

    document
        .get_pages()
        .into_values()
        .map(|page| {
            let content = Content::decode(&document.get_page_content(page)).unwrap();
            let text = content
                .operations
                .iter()
                .find(|operation| operation.operator == "Tj")
                .expect("the page shows text");

            String::from_utf8(text.operands[0].as_str().unwrap().to_vec()).unwrap()
        })
        .collect()
}

/// The first page is Letter-sized and has resources of its own. The others are A4, and inherit their
/// size and resources from the page tree. PDF writers make either.
fn document(texts: &[&str]) -> Document {
    let mut document = Document::with_version("1.5");
    let pages_id = document.new_object_id();
    let font_id = document.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => "Helvetica",
    });
    let fonts_id = document.add_object(dictionary! { "F1" => font_id });

    let kids: Vec<Object> = texts
        .iter()
        .enumerate()
        .map(|(index, text)| {
            let content = Content {
                operations: vec![
                    Operation::new("BT", vec![]),
                    Operation::new("Tf", vec!["F1".into(), 24.into()]),
                    Operation::new("Td", vec![72.into(), 720.into()]),
                    Operation::new("Tj", vec![Object::string_literal(*text)]),
                    Operation::new("ET", vec![]),
                ],
            };
            let content_id =
                document.add_object(Stream::new(dictionary! {}, content.encode().unwrap()));

            let mut page = dictionary! {
                "Type" => "Page",
                "Parent" => pages_id,
                "Contents" => content_id,
            };
            if index == 0 {
                page.set("MediaBox", LETTER.to_vec());
                page.set("Resources", dictionary! { "Font" => fonts_id });
            }

            document.add_object(page).into()
        })
        .collect();

    document.objects.insert(
        pages_id,
        dictionary! {
            "Type" => "Pages",
            "Count" => kids.len() as i64,
            "Kids" => kids,
            "Resources" => dictionary! { "Font" => fonts_id },
            "MediaBox" => A4.to_vec(),
        }
        .into(),
    );
    let catalog_id = document.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    document.trailer.set("Root", catalog_id);

    document
}

fn save(mut document: Document) -> Vec<u8> {
    let mut bytes = Vec::new();
    document.save_to(&mut bytes).unwrap();

    bytes
}
