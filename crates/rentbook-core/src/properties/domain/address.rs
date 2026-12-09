use super::errors::PropertiesError;

/// A property's postal address. `new` enforces completeness when a record is saved;
/// `restore` loads whatever was stored, including addresses still awaiting review.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropertyAddress {
    street: String,
    house_number: Option<String>,
    city: String,
    postal_code: Option<String>,
    country: String,
    needs_review: bool,
    preserved_lines: Vec<String>,
}

/// Every stored value of an address, as `PropertyAddress::restore` takes it back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropertyAddressParts {
    pub street: String,
    pub house_number: Option<String>,
    pub city: String,
    pub postal_code: Option<String>,
    pub country: String,
    pub needs_review: bool,
    pub preserved_lines: Vec<String>,
}

impl PropertyAddress {
    /// Checks street, then city, then country, and returns the first refusal.
    pub fn new(
        street: &str,
        house_number: Option<&str>,
        city: &str,
        postal_code: Option<&str>,
        country: &str,
    ) -> Result<Self, PropertiesError> {
        let street = required(street).ok_or(PropertiesError::MissingStreet)?;
        let city = required(city).ok_or(PropertiesError::MissingCity)?;
        let country = country_code(country).ok_or(PropertiesError::InvalidCountryCode)?;
        Ok(Self {
            street,
            house_number: house_number.and_then(required),
            city,
            postal_code: postal_code.and_then(required),
            country,
            needs_review: false,
            preserved_lines: Vec::new(),
        })
    }

    pub fn restore(parts: PropertyAddressParts) -> Self {
        Self {
            street: parts.street,
            house_number: parts.house_number,
            city: parts.city,
            postal_code: parts.postal_code,
            country: parts.country,
            needs_review: parts.needs_review,
            preserved_lines: parts.preserved_lines,
        }
    }

    pub fn street(&self) -> &str {
        &self.street
    }

    pub fn house_number(&self) -> Option<&str> {
        self.house_number.as_deref()
    }

    pub fn city(&self) -> &str {
        &self.city
    }

    pub fn postal_code(&self) -> Option<&str> {
        self.postal_code.as_deref()
    }

    pub fn country(&self) -> &str {
        &self.country
    }

    pub fn needs_review(&self) -> bool {
        self.needs_review
    }

    pub fn preserved_lines(&self) -> &[String] {
        &self.preserved_lines
    }
}

fn required(value: &str) -> Option<String> {
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

fn country_code(value: &str) -> Option<String> {
    let value = value.trim();
    (value.len() == 2 && value.bytes().all(|byte| byte.is_ascii_alphabetic()))
        .then(|| value.to_ascii_uppercase())
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn parts_of(address: &PropertyAddress) -> PropertyAddressParts {
        PropertyAddressParts {
            street: address.street().to_owned(),
            house_number: address.house_number().map(str::to_owned),
            city: address.city().to_owned(),
            postal_code: address.postal_code().map(str::to_owned),
            country: address.country().to_owned(),
            needs_review: address.needs_review(),
            preserved_lines: address.preserved_lines().to_vec(),
        }
    }

    #[test]
    fn inv_p2_street_city_and_country_are_required() {
        assert_eq!(
            PropertyAddress::new("   ", None, "Testville", None, "ZZ"),
            Err(PropertiesError::MissingStreet)
        );
        assert_eq!(
            PropertyAddress::new("Invented Lane", None, "   ", None, "ZZ"),
            Err(PropertiesError::MissingCity)
        );
        assert_eq!(
            PropertyAddress::new("Invented Lane", None, "Testville", None, ""),
            Err(PropertiesError::InvalidCountryCode)
        );
    }

    #[test]
    fn inv_p2_refusals_come_in_street_city_country_order() {
        assert_eq!(
            PropertyAddress::new(" ", None, " ", None, "Z"),
            Err(PropertiesError::MissingStreet)
        );
        assert_eq!(
            PropertyAddress::new("Invented Lane", None, " ", None, "Z"),
            Err(PropertiesError::MissingCity)
        );
    }

    #[test]
    fn inv_p2_house_number_and_postal_code_are_optional() {
        let blank =
            PropertyAddress::new("Invented Lane", Some("  "), "Testville", Some("  "), "ZZ")
                .unwrap();
        assert_eq!(blank.house_number(), None);
        assert_eq!(blank.postal_code(), None);

        let absent = PropertyAddress::new("Invented Lane", None, "Testville", None, "ZZ").unwrap();
        assert_eq!(absent.house_number(), None);
        assert_eq!(absent.postal_code(), None);

        let filled = PropertyAddress::new(
            "Invented Lane",
            Some(" 7 "),
            "Testville",
            Some(" 00000 "),
            "ZZ",
        )
        .unwrap();
        assert_eq!(filled.house_number(), Some("7"));
        assert_eq!(filled.postal_code(), Some("00000"));
    }

    #[test]
    fn inv_p2_country_code_is_two_letters_stored_uppercase() {
        let address =
            PropertyAddress::new(" 7 Invented Lane ", None, " Testville ", None, " zz ").unwrap();
        assert_eq!(address.street(), "7 Invented Lane");
        assert_eq!(address.city(), "Testville");
        assert_eq!(address.country(), "ZZ");

        for country in ["Z", "ZZZ", "1A", "", "ÄB"] {
            assert_eq!(
                PropertyAddress::new("Invented Lane", None, "Testville", None, country),
                Err(PropertiesError::InvalidCountryCode),
                "{country:?}"
            );
        }
    }

    #[test]
    fn inv_p2_a_saved_address_needs_no_review_and_keeps_no_old_lines() {
        let address = PropertyAddress::new("Invented Lane", None, "Testville", None, "ZZ").unwrap();
        assert!(!address.needs_review());
        assert!(address.preserved_lines().is_empty());
    }

    #[test]
    fn inv_p2_restore_accepts_an_incomplete_needs_review_address() {
        let parts = PropertyAddressParts {
            street: String::new(),
            house_number: None,
            city: String::new(),
            postal_code: None,
            country: String::new(),
            needs_review: true,
            preserved_lines: vec!["Flat 2".into(), "Testville ZZ".into()],
        };

        let address = PropertyAddress::restore(parts.clone());

        assert_eq!(address.street(), "");
        assert_eq!(address.city(), "");
        assert_eq!(address.country(), "");
        assert!(address.needs_review());
        assert_eq!(address.preserved_lines(), ["Flat 2", "Testville ZZ"]);
        assert_eq!(parts_of(&address), parts);
    }

    #[test]
    fn inv_p2_restore_keeps_stored_values_unnormalised() {
        let address = PropertyAddress::restore(PropertyAddressParts {
            street: " Invented Lane ".into(),
            house_number: Some(" ".into()),
            city: "Testville".into(),
            postal_code: None,
            country: "zz".into(),
            needs_review: false,
            preserved_lines: vec!["kept".into()],
        });

        assert_eq!(address.street(), " Invented Lane ");
        assert_eq!(address.house_number(), Some(" "));
        assert_eq!(address.country(), "zz");
        assert_eq!(address.preserved_lines(), ["kept"]);
    }

    fn padded(core: impl Strategy<Value = String>) -> impl Strategy<Value = (String, String)> {
        (core, " {0,3}", " {0,3}")
            .prop_map(|(core, before, after)| (core.clone(), format!("{before}{core}{after}")))
    }

    proptest! {
        #[test]
        fn inv_p2_any_non_blank_street_and_city_with_a_two_letter_code_is_accepted(
            (street, padded_street) in padded("[A-Za-z0-9][A-Za-z0-9 ]{0,20}[A-Za-z0-9]|[A-Za-z0-9]"),
            (city, padded_city) in padded("[A-Za-z][A-Za-z ]{0,20}[A-Za-z]|[A-Za-z]"),
            (code, padded_code) in padded("[A-Za-z]{2}"),
        ) {
            let address =
                PropertyAddress::new(&padded_street, None, &padded_city, None, &padded_code).unwrap();

            prop_assert_eq!(address.street(), street.as_str());
            prop_assert_eq!(address.city(), city.as_str());
            prop_assert_eq!(address.country(), code.to_ascii_uppercase());
            prop_assert!(!address.needs_review());
        }

        #[test]
        fn inv_p2_restored_parts_read_back_unchanged(
            street in ".{0,12}",
            house_number in proptest::option::of(".{0,6}"),
            city in ".{0,12}",
            postal_code in proptest::option::of(".{0,8}"),
            country in ".{0,3}",
            needs_review in any::<bool>(),
            preserved_lines in proptest::collection::vec(".{0,12}", 0..4),
        ) {
            let parts = PropertyAddressParts {
                street, house_number, city, postal_code, country, needs_review, preserved_lines,
            };

            prop_assert_eq!(parts_of(&PropertyAddress::restore(parts.clone())), parts);
        }
    }
}
