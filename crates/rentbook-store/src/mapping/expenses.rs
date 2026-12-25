use rentbook_core::expenses::domain::SeededCategoryKey;

use super::MappingError;

pub(crate) fn seed_key_text(key: SeededCategoryKey) -> &'static str {
    match key {
        SeededCategoryKey::Repair => "REPAIR",
        SeededCategoryKey::Insurance => "INSURANCE",
        SeededCategoryKey::PropertyTax => "PROPERTY_TAX",
        SeededCategoryKey::BuildingFees => "BUILDING_FEES",
        SeededCategoryKey::AgentFees => "AGENT_FEES",
        SeededCategoryKey::Accountant => "ACCOUNTANT",
        SeededCategoryKey::BankFees => "BANK_FEES",
        SeededCategoryKey::MortgageInterest => "MORTGAGE_INTEREST",
        SeededCategoryKey::Other => "OTHER",
    }
}

pub(crate) fn seed_key_from_text(text: &str) -> Result<SeededCategoryKey, MappingError> {
    match text {
        "REPAIR" => Ok(SeededCategoryKey::Repair),
        "INSURANCE" => Ok(SeededCategoryKey::Insurance),
        "PROPERTY_TAX" => Ok(SeededCategoryKey::PropertyTax),
        "BUILDING_FEES" => Ok(SeededCategoryKey::BuildingFees),
        "AGENT_FEES" => Ok(SeededCategoryKey::AgentFees),
        "ACCOUNTANT" => Ok(SeededCategoryKey::Accountant),
        "BANK_FEES" => Ok(SeededCategoryKey::BankFees),
        "MORTGAGE_INTEREST" => Ok(SeededCategoryKey::MortgageInterest),
        "OTHER" => Ok(SeededCategoryKey::Other),
        other => Err(MappingError::UnknownCategory(other.to_owned())),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn every_seed_key_has_its_own_fixed_text_that_reads_back() {
        let texts: BTreeSet<_> = SeededCategoryKey::ALL.map(seed_key_text).into();
        assert_eq!(texts.len(), SeededCategoryKey::ALL.len());
        for key in SeededCategoryKey::ALL {
            assert_eq!(seed_key_from_text(seed_key_text(key)).unwrap(), key);
        }
    }

    #[test]
    fn unknown_or_differently_cased_text_is_rejected() {
        for bad in ["Plumbing", "Repair", "repair", "Other", "PROPERTYTAX", ""] {
            assert!(
                matches!(
                    seed_key_from_text(bad),
                    Err(MappingError::UnknownCategory(_))
                ),
                "{bad:?} accepted"
            );
        }
    }
}
