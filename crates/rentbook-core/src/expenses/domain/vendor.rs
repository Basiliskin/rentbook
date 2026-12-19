use crate::shared::{is_plausible_email, VendorId};

use super::errors::ExpensesError;
use super::expense::MAX_NOTE_CHARS;

/// What the landlord records about someone they pay. Deliberately no payment details.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VendorDetails {
    pub name: String,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub address: Option<String>,
    pub business_number: Option<String>,
    pub note: Option<String>,
}

/// Every value of a stored vendor, as `Vendor::restore` takes it back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VendorParts {
    pub id: VendorId,
    pub details: VendorDetails,
    pub hidden: bool,
}

/// Name uniqueness (INV-E2) needs every other vendor, so the use cases check it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Vendor {
    id: VendorId,
    details: VendorDetails,
    hidden: bool,
}

impl Vendor {
    pub fn new(id: VendorId, details: VendorDetails) -> Result<Self, ExpensesError> {
        Ok(Self {
            id,
            details: checked(details)?,
            hidden: false,
        })
    }

    /// Stored values are not re-checked, so a vendor saved under older rules still loads.
    pub fn restore(parts: VendorParts) -> Result<Self, ExpensesError> {
        Ok(Self {
            id: parts.id,
            details: normalized(parts.details)?,
            hidden: parts.hidden,
        })
    }

    /// Replaces every field; renaming keeps the same vendor, so every Expense shows the new name.
    pub fn edit(&mut self, details: VendorDetails) -> Result<(), ExpensesError> {
        self.details = checked(details)?;
        Ok(())
    }

    pub fn set_hidden(&mut self, hidden: bool) {
        self.hidden = hidden;
    }

    pub fn id(&self) -> VendorId {
        self.id
    }

    pub fn name(&self) -> &str {
        &self.details.name
    }

    /// INV-E2: names match after trimming, ignoring case in any script.
    pub fn has_name(&self, name: &str) -> bool {
        name_key(&self.details.name) == name_key(name)
    }

    pub fn phone(&self) -> Option<&str> {
        self.details.phone.as_deref()
    }

    pub fn email(&self) -> Option<&str> {
        self.details.email.as_deref()
    }

    pub fn address(&self) -> Option<&str> {
        self.details.address.as_deref()
    }

    pub fn business_number(&self) -> Option<&str> {
        self.details.business_number.as_deref()
    }

    pub fn note(&self) -> Option<&str> {
        self.details.note.as_deref()
    }

    pub fn is_hidden(&self) -> bool {
        self.hidden
    }

    pub fn into_parts(self) -> VendorParts {
        VendorParts {
            id: self.id,
            details: self.details,
            hidden: self.hidden,
        }
    }
}

/// INV-E4: the vendors an Expense form may offer — every visible one, plus the one the Expense
/// already names even if it is hidden — sorted by name ignoring case.
pub fn pickable_vendors(vendors: Vec<Vendor>, current: Option<VendorId>) -> Vec<Vendor> {
    let mut pickable: Vec<Vendor> = vendors
        .into_iter()
        .filter(|vendor| !vendor.hidden || Some(vendor.id) == current)
        .collect();
    pickable.sort_by_cached_key(|vendor| (name_key(&vendor.details.name), vendor.id));
    pickable
}

fn name_key(name: &str) -> String {
    name.trim().to_lowercase()
}

fn checked(details: VendorDetails) -> Result<VendorDetails, ExpensesError> {
    let details = normalized(details)?;
    if details
        .email
        .as_deref()
        .is_some_and(|email| !is_plausible_email(email))
    {
        return Err(ExpensesError::InvalidVendorEmail);
    }
    if details
        .note
        .as_deref()
        .is_some_and(|note| note.chars().count() > MAX_NOTE_CHARS)
    {
        return Err(ExpensesError::VendorNoteTooLong);
    }
    Ok(details)
}

fn normalized(details: VendorDetails) -> Result<VendorDetails, ExpensesError> {
    let name = details.name.trim();
    if name.is_empty() {
        return Err(ExpensesError::EmptyVendorName);
    }
    Ok(VendorDetails {
        name: name.to_owned(),
        phone: optional(details.phone),
        email: optional(details.email),
        address: optional(details.address),
        business_number: optional(details.business_number),
        note: optional(details.note),
    })
}

fn optional(value: Option<String>) -> Option<String> {
    value
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(name: &str) -> VendorDetails {
        VendorDetails {
            name: name.into(),
            ..VendorDetails::default()
        }
    }

    fn vendor(raw: u64, name: &str) -> Vendor {
        Vendor::new(VendorId::from_raw(raw), named(name)).unwrap()
    }

    fn hidden(raw: u64, name: &str) -> Vendor {
        let mut vendor = vendor(raw, name);
        vendor.set_hidden(true);
        vendor
    }

    fn names(vendors: &[Vendor]) -> Vec<&str> {
        vendors.iter().map(Vendor::name).collect()
    }

    #[test]
    fn a_blank_name_is_refused_on_create_edit_and_restore() {
        let mut kept = vendor(1, "Invented Plumbing");

        assert_eq!(
            Vendor::new(VendorId::from_raw(2), named("  ")),
            Err(ExpensesError::EmptyVendorName)
        );
        assert_eq!(kept.edit(named("")), Err(ExpensesError::EmptyVendorName));
        assert_eq!(
            Vendor::restore(VendorParts {
                id: VendorId::from_raw(3),
                details: named(" "),
                hidden: false,
            }),
            Err(ExpensesError::EmptyVendorName)
        );
        assert_eq!(kept.name(), "Invented Plumbing");
    }

    #[test]
    fn every_field_is_trimmed_and_blank_optional_fields_are_dropped() {
        let vendor = Vendor::new(
            VendorId::from_raw(1),
            VendorDetails {
                name: "  Invented Plumbing ".into(),
                phone: Some("   ".into()),
                email: Some(" pat@example.test ".into()),
                address: Some(" 1 Invented St ".into()),
                business_number: Some("\t".into()),
                note: Some(" ".into()),
            },
        )
        .unwrap();

        assert_eq!(vendor.name(), "Invented Plumbing");
        assert_eq!(vendor.phone(), None);
        assert_eq!(vendor.email(), Some("pat@example.test"));
        assert_eq!(vendor.address(), Some("1 Invented St"));
        assert_eq!(vendor.business_number(), None);
        assert_eq!(vendor.note(), None);
        assert!(!vendor.is_hidden());
    }

    #[test]
    fn an_implausible_email_is_refused_and_a_plausible_one_kept() {
        let with_email = |email: &str| VendorDetails {
            email: Some(email.into()),
            ..named("Invented Plumbing")
        };
        let mut vendor =
            Vendor::new(VendorId::from_raw(1), with_email("pat@example.test")).unwrap();

        assert_eq!(
            Vendor::new(VendorId::from_raw(2), with_email("not-an-email")),
            Err(ExpensesError::InvalidVendorEmail)
        );
        assert_eq!(
            vendor.edit(with_email("not-an-email")),
            Err(ExpensesError::InvalidVendorEmail)
        );
        assert_eq!(vendor.email(), Some("pat@example.test"));
    }

    #[test]
    fn a_note_may_hold_two_thousand_characters_of_any_script() {
        let with_note = |note: String| VendorDetails {
            note: Some(note),
            ..named("Invented Plumbing")
        };
        let hebrew = "ש".repeat(MAX_NOTE_CHARS);

        let vendor = Vendor::new(VendorId::from_raw(1), with_note(hebrew.clone())).unwrap();
        assert_eq!(vendor.note(), Some(hebrew.as_str()));
        assert_eq!(
            Vendor::new(
                VendorId::from_raw(2),
                with_note("x".repeat(MAX_NOTE_CHARS + 1))
            ),
            Err(ExpensesError::VendorNoteTooLong)
        );
    }

    #[test]
    fn restore_loads_a_stored_vendor_that_breaks_the_save_time_rules() {
        let restored = Vendor::restore(VendorParts {
            id: VendorId::from_raw(4),
            details: VendorDetails {
                email: Some(" not-an-email ".into()),
                note: Some("x".repeat(MAX_NOTE_CHARS + 1)),
                ..named(" Invented Plumbing ")
            },
            hidden: true,
        })
        .unwrap();

        assert_eq!(restored.name(), "Invented Plumbing");
        assert_eq!(restored.email(), Some("not-an-email"));
        assert_eq!(restored.note().map(|note| note.chars().count()), Some(2001));
        assert!(restored.is_hidden());
    }

    #[test]
    fn restore_round_trips_through_parts() {
        let vendor = hidden(5, "Invented Plumbing");

        assert_eq!(Vendor::restore(vendor.clone().into_parts()), Ok(vendor));
    }

    #[test]
    fn names_match_after_trimming_ignoring_case_in_any_script() {
        let vendor = vendor(1, "ÖLTANK Service");

        assert!(vendor.has_name("  öltank service "));
        assert!(!vendor.has_name("Öltank Services"));
    }

    #[test]
    fn inv_e4_only_visible_vendors_are_pickable_when_none_is_current() {
        let vendors = vec![
            vendor(1, "Zed Roofing"),
            hidden(2, "Old Glazier"),
            vendor(3, "bob"),
        ];

        assert_eq!(
            names(&pickable_vendors(vendors, None)),
            ["bob", "Zed Roofing"]
        );
    }

    #[test]
    fn inv_e4_the_hidden_current_vendor_stays_pickable_once() {
        let vendors = vec![
            vendor(1, "Zed Roofing"),
            hidden(2, "Old Glazier"),
            hidden(3, "Gone Painter"),
        ];

        assert_eq!(
            names(&pickable_vendors(vendors, Some(VendorId::from_raw(2)))),
            ["Old Glazier", "Zed Roofing"]
        );
    }

    #[test]
    fn inv_e4_a_visible_current_vendor_is_not_listed_twice() {
        let vendors = vec![vendor(1, "Zed Roofing"), vendor(2, "Acme Glazing")];

        assert_eq!(
            names(&pickable_vendors(vendors, Some(VendorId::from_raw(1)))),
            ["Acme Glazing", "Zed Roofing"]
        );
    }
}
