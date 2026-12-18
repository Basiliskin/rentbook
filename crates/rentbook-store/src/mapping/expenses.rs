use rentbook_core::expenses::domain::ExpenseCategory;

use super::MappingError;

pub(crate) fn category_text(category: ExpenseCategory) -> &'static str {
    match category {
        ExpenseCategory::Repair => "REPAIR",
        ExpenseCategory::Insurance => "INSURANCE",
        ExpenseCategory::PropertyTax => "PROPERTY_TAX",
        ExpenseCategory::BuildingFees => "BUILDING_FEES",
        ExpenseCategory::AgentFees => "AGENT_FEES",
        ExpenseCategory::Accountant => "ACCOUNTANT",
        ExpenseCategory::BankFees => "BANK_FEES",
        ExpenseCategory::MortgageInterest => "MORTGAGE_INTEREST",
        ExpenseCategory::Other => "OTHER",
    }
}

pub(crate) fn category_from_text(text: &str) -> Result<ExpenseCategory, MappingError> {
    match text {
        "REPAIR" => Ok(ExpenseCategory::Repair),
        "INSURANCE" => Ok(ExpenseCategory::Insurance),
        "PROPERTY_TAX" => Ok(ExpenseCategory::PropertyTax),
        "BUILDING_FEES" => Ok(ExpenseCategory::BuildingFees),
        "AGENT_FEES" => Ok(ExpenseCategory::AgentFees),
        "ACCOUNTANT" => Ok(ExpenseCategory::Accountant),
        "BANK_FEES" => Ok(ExpenseCategory::BankFees),
        "MORTGAGE_INTEREST" => Ok(ExpenseCategory::MortgageInterest),
        "OTHER" => Ok(ExpenseCategory::Other),
        other => Err(MappingError::UnknownCategory(other.to_owned())),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn every_category_has_its_own_fixed_text_that_reads_back() {
        let texts: BTreeSet<_> = ExpenseCategory::ALL.map(category_text).into();
        assert_eq!(texts.len(), ExpenseCategory::ALL.len());
        for category in ExpenseCategory::ALL {
            assert_eq!(
                category_from_text(category_text(category)).unwrap(),
                category
            );
        }
    }

    #[test]
    fn unknown_or_differently_cased_text_is_rejected() {
        for bad in ["Plumbing", "Repair", "repair", "Other", ""] {
            assert!(
                matches!(
                    category_from_text(bad),
                    Err(MappingError::UnknownCategory(_))
                ),
                "{bad:?} accepted"
            );
        }
    }
}
