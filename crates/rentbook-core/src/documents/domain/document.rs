use time::Date;

use crate::shared::DocumentId;

use super::errors::DocumentsError;

pub const MAX_DOCUMENT_BYTES: u64 = 25 * 1024 * 1024;
pub const MAX_NAME_CHARS: usize = 255;
pub const MAX_NOTE_CHARS: usize = 2000;

/// The kinds of record a document can be filed against. Adding one is one more variant here and
/// one more arm wherever existence is checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EntityKind {
    Property,
    Unit,
    Lease,
    Tenant,
    Expense,
    Vendor,
}

impl EntityKind {
    pub fn as_text(self) -> &'static str {
        match self {
            EntityKind::Property => "property",
            EntityKind::Unit => "unit",
            EntityKind::Lease => "lease",
            EntityKind::Tenant => "tenant",
            EntityKind::Expense => "expense",
            EntityKind::Vendor => "vendor",
        }
    }

    pub fn parse(text: &str) -> Result<Self, DocumentsError> {
        match text {
            "property" => Ok(EntityKind::Property),
            "unit" => Ok(EntityKind::Unit),
            "lease" => Ok(EntityKind::Lease),
            "tenant" => Ok(EntityKind::Tenant),
            "expense" => Ok(EntityKind::Expense),
            "vendor" => Ok(EntityKind::Vendor),
            _ => Err(DocumentsError::UnknownEntityKind),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DocumentLink {
    pub kind: EntityKind,
    pub entity_id: u64,
}

/// The name of an encrypted blob file. Only lowercase hex is accepted, so a path joined from it
/// stays inside the blobs folder and one file has exactly one address.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BlobAddress(String);

impl BlobAddress {
    const LEN: usize = 64;

    pub fn parse(text: &str) -> Result<Self, DocumentsError> {
        let is_lower_hex = |b: &u8| b.is_ascii_digit() || (b'a'..=b'f').contains(b);
        if text.len() == Self::LEN && text.as_bytes().iter().all(is_lower_hex) {
            Ok(Self(text.to_owned()))
        } else {
            Err(DocumentsError::InvalidBlobAddress)
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A file type the app can show in place, recognised from its leading bytes rather than from the
/// name or the type the sender claimed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ViewableKind {
    Png,
    Jpeg,
    Gif,
    Webp,
    Pdf,
}

impl ViewableKind {
    pub const ALL: [ViewableKind; 5] = [
        ViewableKind::Png,
        ViewableKind::Jpeg,
        ViewableKind::Gif,
        ViewableKind::Webp,
        ViewableKind::Pdf,
    ];

    pub fn sniff(bytes: &[u8]) -> Option<Self> {
        if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            Some(ViewableKind::Png)
        } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
            Some(ViewableKind::Jpeg)
        } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
            Some(ViewableKind::Gif)
        } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
            Some(ViewableKind::Webp)
        } else if bytes.starts_with(b"%PDF") {
            Some(ViewableKind::Pdf)
        } else {
            None
        }
    }

    pub fn mime(self) -> &'static str {
        match self {
            ViewableKind::Png => "image/png",
            ViewableKind::Jpeg => "image/jpeg",
            ViewableKind::Gif => "image/gif",
            ViewableKind::Webp => "image/webp",
            ViewableKind::Pdf => "application/pdf",
        }
    }
}

/// How the Documents page groups files. Decided by the kind sniffed when the file was attached, so a
/// file whose name or claimed type says PDF but whose bytes are not one counts as Other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FileType {
    Image,
    Pdf,
    Other,
}

impl FileType {
    pub fn of(kind: Option<ViewableKind>) -> Self {
        match kind {
            Some(
                ViewableKind::Png | ViewableKind::Jpeg | ViewableKind::Gif | ViewableKind::Webp,
            ) => FileType::Image,
            Some(ViewableKind::Pdf) => FileType::Pdf,
            None => FileType::Other,
        }
    }
}

/// What is known about the stored file itself, apart from when and where it was filed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentFile {
    pub blob_address: BlobAddress,
    pub size: u64,
    pub mime: String,
    pub original_name: String,
    pub viewable_kind: Option<ViewableKind>,
}

/// Every value of a stored document, as `Document::restore` takes it back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentParts {
    pub id: DocumentId,
    pub file: DocumentFile,
    pub added_at: Date,
    pub links: Vec<DocumentLink>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Document {
    id: DocumentId,
    file: DocumentFile,
    added_at: Date,
    links: Vec<DocumentLink>,
    note: Option<String>,
}

impl Document {
    pub fn attach(
        id: DocumentId,
        file: DocumentFile,
        added_at: Date,
        link: DocumentLink,
    ) -> Result<Self, DocumentsError> {
        Self::new(id, file, added_at, vec![link])
    }

    pub fn unlinked(
        id: DocumentId,
        file: DocumentFile,
        added_at: Date,
    ) -> Result<Self, DocumentsError> {
        Self::new(id, file, added_at, Vec::new())
    }

    fn new(
        id: DocumentId,
        file: DocumentFile,
        added_at: Date,
        links: Vec<DocumentLink>,
    ) -> Result<Self, DocumentsError> {
        if file.size > MAX_DOCUMENT_BYTES {
            return Err(DocumentsError::TooLarge);
        }
        let original_name = file.original_name.trim();
        if original_name.is_empty() {
            return Err(DocumentsError::EmptyName);
        }
        let file = DocumentFile {
            original_name: original_name.to_owned(),
            ..file
        };
        Ok(Self {
            id,
            file,
            added_at,
            links,
            note: None,
        })
    }

    pub fn restore(parts: DocumentParts) -> Self {
        Self {
            id: parts.id,
            file: parts.file,
            added_at: parts.added_at,
            links: parts.links,
            note: parts.note,
        }
    }

    pub fn id(&self) -> DocumentId {
        self.id
    }

    pub fn blob_address(&self) -> &BlobAddress {
        &self.file.blob_address
    }

    pub fn size(&self) -> u64 {
        self.file.size
    }

    pub fn mime(&self) -> &str {
        &self.file.mime
    }

    pub fn original_name(&self) -> &str {
        &self.file.original_name
    }

    pub fn viewable_kind(&self) -> Option<ViewableKind> {
        self.file.viewable_kind
    }

    pub fn file_type(&self) -> FileType {
        FileType::of(self.file.viewable_kind)
    }

    pub fn added_at(&self) -> Date {
        self.added_at
    }

    pub fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }

    pub fn links(&self) -> &[DocumentLink] {
        &self.links
    }

    pub fn is_linked_to(&self, kind: EntityKind, entity_id: u64) -> bool {
        self.links
            .iter()
            .any(|link| link.kind == kind && link.entity_id == entity_id)
    }

    /// Files the document under a record unless it is already there, and returns whether it changed.
    pub fn link_to(&mut self, link: DocumentLink) -> bool {
        if self.is_linked_to(link.kind, link.entity_id) {
            return false;
        }
        self.links.push(link);
        true
    }

    pub fn remove_links_to(&mut self, kind: EntityKind, entity_id: u64) {
        self.links
            .retain(|link| !(link.kind == kind && link.entity_id == entity_id));
    }

    pub fn has_links(&self) -> bool {
        !self.links.is_empty()
    }

    /// Duplicate names are allowed; only the stored name changes.
    pub fn rename(&mut self, name: &str) -> Result<(), DocumentsError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(DocumentsError::EmptyName);
        }
        if name.chars().count() > MAX_NAME_CHARS {
            return Err(DocumentsError::NameTooLong);
        }
        self.file.original_name = name.to_owned();
        Ok(())
    }

    /// A blank note clears it.
    pub fn set_note(&mut self, note: Option<&str>) -> Result<(), DocumentsError> {
        let note = note.map(str::trim).filter(|note| !note.is_empty());
        if note.is_some_and(|note| note.chars().count() > MAX_NOTE_CHARS) {
            return Err(DocumentsError::NoteTooLong);
        }
        self.note = note.map(str::to_owned);
        Ok(())
    }

    pub fn into_parts(self) -> DocumentParts {
        DocumentParts {
            id: self.id,
            file: self.file,
            added_at: self.added_at,
            links: self.links,
            note: self.note,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::date;

    const ADDRESS: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn file(size: u64, name: &str) -> DocumentFile {
        DocumentFile {
            blob_address: BlobAddress::parse(ADDRESS).unwrap(),
            size,
            mime: "application/pdf".into(),
            original_name: name.into(),
            viewable_kind: Some(ViewableKind::Pdf),
        }
    }

    fn lease_link() -> DocumentLink {
        DocumentLink {
            kind: EntityKind::Lease,
            entity_id: 3,
        }
    }

    fn attach(size: u64, name: &str) -> Result<Document, DocumentsError> {
        Document::attach(
            DocumentId::from_raw(1),
            file(size, name),
            date!(2026 - 03 - 01),
            lease_link(),
        )
    }

    #[test]
    fn inv_d3_document_over_25_mib_is_refused() {
        assert_eq!(MAX_DOCUMENT_BYTES, 26_214_400);
        assert!(attach(26_214_400, "lease.pdf").is_ok());
        assert_eq!(
            attach(26_214_401, "lease.pdf"),
            Err(DocumentsError::TooLarge)
        );
    }

    #[test]
    fn a_document_needs_a_name_and_keeps_it_trimmed() {
        assert_eq!(attach(10, "   "), Err(DocumentsError::EmptyName));
        let document = attach(10, "  signed lease.pdf ").unwrap();
        assert_eq!(document.original_name(), "signed lease.pdf");
        assert_eq!(document.links(), &[lease_link()]);
    }

    #[test]
    fn rename_and_note_count_characters_not_bytes() {
        let mut document = attach(10, "lease.pdf").unwrap();
        let hebrew_name = "א".repeat(MAX_NAME_CHARS);
        document.rename(&format!("  {hebrew_name}  ")).unwrap();
        assert_eq!(document.original_name(), hebrew_name);
        assert_eq!(
            document.rename(&"א".repeat(MAX_NAME_CHARS + 1)),
            Err(DocumentsError::NameTooLong)
        );
        assert_eq!(document.original_name(), hebrew_name);

        document
            .set_note(Some(&"é".repeat(MAX_NOTE_CHARS)))
            .unwrap();
        assert_eq!(
            document.set_note(Some(&"é".repeat(MAX_NOTE_CHARS + 1))),
            Err(DocumentsError::NoteTooLong)
        );
        assert_eq!(
            document.note().map(|n| n.chars().count()),
            Some(MAX_NOTE_CHARS)
        );
        document.set_note(None).unwrap();
        assert_eq!(document.note(), None);
    }

    #[test]
    fn restore_applies_no_name_checks() {
        let long_name = "n".repeat(300);
        let document = Document::restore(DocumentParts {
            id: DocumentId::from_raw(4),
            file: file(10, &long_name),
            added_at: date!(2026 - 03 - 01),
            links: Vec::new(),
            note: Some("   ".into()),
        });
        assert_eq!(document.original_name(), long_name);
        assert_eq!(document.note(), Some("   "));
    }

    #[test]
    fn inv_d6_document_may_have_no_links() {
        let unlinked = |size, name| {
            Document::unlinked(
                DocumentId::from_raw(2),
                file(size, name),
                date!(2026 - 03 - 01),
            )
        };
        let document = unlinked(10, " invented receipt.pdf ").unwrap();
        assert!(document.links().is_empty());
        assert!(!document.has_links());
        assert_eq!(document.original_name(), "invented receipt.pdf");
        assert_eq!(unlinked(10, "  "), Err(DocumentsError::EmptyName));
        assert_eq!(
            unlinked(MAX_DOCUMENT_BYTES + 1, "big.pdf"),
            Err(DocumentsError::TooLarge)
        );
    }

    #[test]
    fn removing_the_last_link_leaves_a_document_with_no_links() {
        let mut document = attach(10, "lease.pdf").unwrap();
        let tenant = DocumentLink {
            kind: EntityKind::Tenant,
            entity_id: 3,
        };
        let mut shared = document.clone();
        shared.link_to(tenant);

        shared.remove_links_to(EntityKind::Lease, 3);
        assert!(shared.has_links());
        assert!(shared.is_linked_to(EntityKind::Tenant, 3));
        assert!(!shared.is_linked_to(EntityKind::Lease, 3));

        document.remove_links_to(EntityKind::Lease, 3);
        assert!(!document.has_links());
    }

    #[test]
    fn inv_d12_a_document_has_at_most_one_link_per_record() {
        let mut document = attach(10, "lease.pdf").unwrap();
        document.remove_links_to(EntityKind::Lease, 3);

        assert!(document.link_to(lease_link()));
        assert!(!document.link_to(lease_link()));
        assert_eq!(document.links(), &[lease_link()]);

        let unit_with_the_same_number = DocumentLink {
            kind: EntityKind::Unit,
            entity_id: 3,
        };
        assert!(document.link_to(unit_with_the_same_number));
        assert_eq!(document.links(), &[lease_link(), unit_with_the_same_number]);
    }

    #[test]
    fn entity_kinds_round_trip_their_text_and_refuse_unknown_text() {
        for kind in [
            EntityKind::Property,
            EntityKind::Unit,
            EntityKind::Lease,
            EntityKind::Tenant,
            EntityKind::Expense,
            EntityKind::Vendor,
        ] {
            assert_eq!(EntityKind::parse(kind.as_text()), Ok(kind));
        }
        assert_eq!(
            EntityKind::parse("boiler"),
            Err(DocumentsError::UnknownEntityKind)
        );
        assert_eq!(
            EntityKind::parse("Lease"),
            Err(DocumentsError::UnknownEntityKind)
        );
    }

    #[test]
    fn blob_address_accepts_64_lowercase_hex_characters() {
        assert_eq!(BlobAddress::parse(ADDRESS).unwrap().as_str(), ADDRESS);
    }

    #[test]
    fn blob_address_refuses_anything_else() {
        let refused = [
            ADDRESS[..63].to_owned(),
            format!("{ADDRESS}0"),
            format!("A{}", &ADDRESS[1..]),
            format!("../{}", &ADDRESS[3..]),
            format!("{}/{}", &ADDRESS[..32], &ADDRESS[33..]),
            format!("{}.{}", &ADDRESS[..32], &ADDRESS[33..]),
            format!("{}g", &ADDRESS[..63]),
            String::new(),
        ];
        for text in refused {
            assert_eq!(
                BlobAddress::parse(&text),
                Err(DocumentsError::InvalidBlobAddress),
                "{text:?} was accepted"
            );
        }
    }

    #[test]
    fn sniff_recognises_each_viewable_kind_by_its_leading_bytes() {
        let cases: [(&[u8], ViewableKind); 6] = [
            (b"\x89PNG\r\n\x1a\n rest", ViewableKind::Png),
            (b"\xFF\xD8\xFF\xE0 rest", ViewableKind::Jpeg),
            (b"GIF87a rest", ViewableKind::Gif),
            (b"GIF89a rest", ViewableKind::Gif),
            (b"RIFF\x10\x00\x00\x00WEBPVP8 ", ViewableKind::Webp),
            (b"%PDF-1.7 rest", ViewableKind::Pdf),
        ];
        for (bytes, kind) in cases {
            assert_eq!(ViewableKind::sniff(bytes), Some(kind));
        }
    }

    #[test]
    fn sniff_returns_none_for_other_and_short_input() {
        assert_eq!(ViewableKind::sniff(b"just some notes\n"), None);
        assert_eq!(ViewableKind::sniff(b""), None);
        assert_eq!(ViewableKind::sniff(b"\x89PN"), None);
        assert_eq!(ViewableKind::sniff(b"RIF"), None);
        assert_eq!(ViewableKind::sniff(b"RIFF\x10\x00\x00\x00WAVEfmt "), None);
        assert_eq!(ViewableKind::sniff(b"RIFF\x10\x00\x00\x00WEB"), None);
    }

    #[test]
    fn each_viewable_kind_has_its_display_type() {
        assert_eq!(ViewableKind::Png.mime(), "image/png");
        assert_eq!(ViewableKind::Jpeg.mime(), "image/jpeg");
        assert_eq!(ViewableKind::Gif.mime(), "image/gif");
        assert_eq!(ViewableKind::Webp.mime(), "image/webp");
        assert_eq!(ViewableKind::Pdf.mime(), "application/pdf");
    }

    #[test]
    fn inv_d15_file_type_comes_from_the_sniffed_kind() {
        for kind in [
            ViewableKind::Png,
            ViewableKind::Jpeg,
            ViewableKind::Gif,
            ViewableKind::Webp,
        ] {
            assert_eq!(FileType::of(Some(kind)), FileType::Image, "{kind:?}");
        }
        assert_eq!(FileType::of(Some(ViewableKind::Pdf)), FileType::Pdf);
        assert_eq!(FileType::of(None), FileType::Other);
        assert_eq!(ViewableKind::ALL.len(), 5);
    }
}
