use crate::shared::ExpenseCategoryId;

use super::errors::ExpensesError;

pub const MAX_CATEGORY_NAME_CHARS: usize = 255;

/// The fixed key of a built-in category. It survives a rename, so a report can still find
/// Mortgage interest however the landlord has named it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SeededCategoryKey {
    Repair,
    Insurance,
    PropertyTax,
    BuildingFees,
    AgentFees,
    Accountant,
    BankFees,
    MortgageInterest,
    Other,
}

impl SeededCategoryKey {
    /// In the order a new vault lists them.
    pub const ALL: [SeededCategoryKey; 9] = [
        SeededCategoryKey::Repair,
        SeededCategoryKey::Insurance,
        SeededCategoryKey::PropertyTax,
        SeededCategoryKey::BuildingFees,
        SeededCategoryKey::AgentFees,
        SeededCategoryKey::Accountant,
        SeededCategoryKey::BankFees,
        SeededCategoryKey::MortgageInterest,
        SeededCategoryKey::Other,
    ];

    pub const fn seeded_name(self) -> &'static str {
        match self {
            SeededCategoryKey::Repair => "Repair",
            SeededCategoryKey::Insurance => "Insurance",
            SeededCategoryKey::PropertyTax => "Property tax",
            SeededCategoryKey::BuildingFees => "Building fees",
            SeededCategoryKey::AgentFees => "Agent fees",
            SeededCategoryKey::Accountant => "Accountant",
            SeededCategoryKey::BankFees => "Bank fees",
            SeededCategoryKey::MortgageInterest => "Mortgage interest",
            SeededCategoryKey::Other => "Other",
        }
    }
}

/// A category name as the landlord typed it, trimmed. Uniqueness (INV-E6) needs every other
/// category, so the use cases check it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CategoryName(String);

impl CategoryName {
    pub fn new(raw: &str) -> Result<Self, ExpensesError> {
        let name = raw.trim();
        if name.is_empty() {
            return Err(ExpensesError::EmptyCategoryName);
        }
        if name.chars().count() > MAX_CATEGORY_NAME_CHARS {
            return Err(ExpensesError::CategoryNameTooLong);
        }
        Ok(Self(name.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    fn key(&self) -> String {
        self.0.to_lowercase()
    }
}

/// Every value of a stored category, as `ExpenseCategory::restore` takes it back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpenseCategoryParts {
    pub id: ExpenseCategoryId,
    pub name: String,
    pub seed_key: Option<SeededCategoryKey>,
}

/// A named class of Expense. The built-in ones carry a seed key; the landlord's own do not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpenseCategory {
    id: ExpenseCategoryId,
    name: String,
    seed_key: Option<SeededCategoryKey>,
}

impl ExpenseCategory {
    pub fn restore(parts: ExpenseCategoryParts) -> Self {
        Self {
            id: parts.id,
            name: parts.name,
            seed_key: parts.seed_key,
        }
    }

    pub fn id(&self) -> ExpenseCategoryId {
        self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn seed_key(&self) -> Option<SeededCategoryKey> {
        self.seed_key
    }

    /// INV-E6: names match after trimming, ignoring case in any script.
    pub fn has_name(&self, name: &CategoryName) -> bool {
        self.name.trim().to_lowercase() == name.key()
    }
}

/// The nine a new vault starts with, ids 1 to 9 in `SeededCategoryKey::ALL` order. The store
/// seeds the same rows in SQL, and its tests hold the two together.
pub fn seeded_expense_categories() -> Vec<ExpenseCategory> {
    (1..)
        .zip(SeededCategoryKey::ALL)
        .map(|(raw, key)| {
            ExpenseCategory::restore(ExpenseCategoryParts {
                id: ExpenseCategoryId::from_raw(raw),
                name: key.seeded_name().to_owned(),
                seed_key: Some(key),
            })
        })
        .collect()
}

/// The id a new vault gives the built-in category with this key, for test fixtures.
#[cfg(any(test, feature = "test-support"))]
pub fn seeded_category_id(key: SeededCategoryKey) -> ExpenseCategoryId {
    seeded_expense_categories()
        .into_iter()
        .find(|category| category.seed_key() == Some(key))
        .map(|category| category.id())
        .expect("every key is seeded")
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn a_new_vault_starts_with_the_nine_in_order_with_distinct_ids() {
        let seeded = seeded_expense_categories();
        let names: Vec<_> = seeded.iter().map(ExpenseCategory::name).collect();
        assert_eq!(
            names,
            [
                "Repair",
                "Insurance",
                "Property tax",
                "Building fees",
                "Agent fees",
                "Accountant",
                "Bank fees",
                "Mortgage interest",
                "Other"
            ]
        );
        let ids: BTreeSet<_> = seeded.iter().map(ExpenseCategory::id).collect();
        assert_eq!(ids.len(), 9);
        let keys: Vec<_> = seeded
            .iter()
            .filter_map(ExpenseCategory::seed_key)
            .collect();
        assert_eq!(keys, SeededCategoryKey::ALL);
    }

    #[test]
    fn a_category_name_is_trimmed_and_must_not_be_empty() {
        assert_eq!(
            CategoryName::new("  Gardening ").unwrap().as_str(),
            "Gardening"
        );
        assert_eq!(
            CategoryName::new("   "),
            Err(ExpensesError::EmptyCategoryName)
        );
        assert_eq!(CategoryName::new(""), Err(ExpensesError::EmptyCategoryName));
    }

    #[test]
    fn a_category_name_is_limited_to_255_characters_not_bytes() {
        let longest = "é".repeat(MAX_CATEGORY_NAME_CHARS);
        assert_eq!(CategoryName::new(&longest).unwrap().as_str(), longest);
        assert_eq!(
            CategoryName::new(&"a".repeat(MAX_CATEGORY_NAME_CHARS + 1)),
            Err(ExpensesError::CategoryNameTooLong)
        );
        let padded = format!("  {}  ", "a".repeat(MAX_CATEGORY_NAME_CHARS));
        assert!(CategoryName::new(&padded).is_ok());
    }

    #[test]
    fn names_match_ignoring_case_in_any_script() {
        let repair = &seeded_expense_categories()[0];
        assert!(repair.has_name(&CategoryName::new(" REPAIR").unwrap()));
        assert!(!repair.has_name(&CategoryName::new("Repairs").unwrap()));
        let custom = ExpenseCategory::restore(ExpenseCategoryParts {
            id: ExpenseCategoryId::from_raw(10),
            name: "ÖLTANK".into(),
            seed_key: None,
        });
        assert!(custom.has_name(&CategoryName::new("öltank").unwrap()));
    }

    #[test]
    fn the_fixture_id_is_the_seeded_one() {
        assert_eq!(
            seeded_category_id(SeededCategoryKey::Repair),
            ExpenseCategoryId::from_raw(1)
        );
        assert_eq!(
            seeded_category_id(SeededCategoryKey::Other),
            ExpenseCategoryId::from_raw(9)
        );
    }
}
