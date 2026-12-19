use crate::application::AppError;
use crate::expenses::domain::{ExpensesError, Vendor, VendorDetails};
use crate::shared::VendorId;

use super::ports::VendorRepository;

pub fn add_vendor(
    vendors: &mut dyn VendorRepository,
    details: VendorDetails,
) -> Result<VendorId, AppError> {
    let vendor = Vendor::new(vendors.next_id()?, details)?;
    check_name_free(vendors, &vendor)?;
    vendors.save(&vendor)?;
    Ok(vendor.id())
}

pub fn edit_vendor(
    vendors: &mut dyn VendorRepository,
    id: VendorId,
    details: VendorDetails,
) -> Result<(), AppError> {
    let mut vendor = vendors.get(id)?.ok_or(AppError::VendorNotFound(id))?;
    vendor.edit(details)?;
    check_name_free(vendors, &vendor)?;
    vendors.save(&vendor)?;
    Ok(())
}

pub fn set_vendor_hidden(
    vendors: &mut dyn VendorRepository,
    id: VendorId,
    hidden: bool,
) -> Result<(), AppError> {
    let mut vendor = vendors.get(id)?.ok_or(AppError::VendorNotFound(id))?;
    vendor.set_hidden(hidden);
    vendors.save(&vendor)?;
    Ok(())
}

/// INV-E2: hidden vendors keep their names taken, so unhiding can never create a duplicate.
fn check_name_free(vendors: &dyn VendorRepository, vendor: &Vendor) -> Result<(), AppError> {
    let taken = vendors
        .list()?
        .iter()
        .any(|other| other.id() != vendor.id() && other.has_name(vendor.name()));
    if taken {
        return Err(ExpensesError::DuplicateVendorName.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::expenses::application::VendorRepositoryError;

    #[derive(Default)]
    struct Vendors(BTreeMap<VendorId, Vendor>);

    impl VendorRepository for Vendors {
        fn next_id(&self) -> Result<VendorId, VendorRepositoryError> {
            let highest = self.0.keys().last().map_or(0, VendorId::raw);
            Ok(VendorId::from_raw(highest + 1))
        }
        fn get(&self, id: VendorId) -> Result<Option<Vendor>, VendorRepositoryError> {
            Ok(self.0.get(&id).cloned())
        }
        fn save(&mut self, vendor: &Vendor) -> Result<(), VendorRepositoryError> {
            self.0.insert(vendor.id(), vendor.clone());
            Ok(())
        }
        fn remove(&mut self, id: VendorId) -> Result<(), VendorRepositoryError> {
            self.0.remove(&id);
            Ok(())
        }
        fn list(&self) -> Result<Vec<Vendor>, VendorRepositoryError> {
            Ok(self.0.values().cloned().collect())
        }
    }

    struct BrokenVendors;

    impl VendorRepository for BrokenVendors {
        fn next_id(&self) -> Result<VendorId, VendorRepositoryError> {
            Err(VendorRepositoryError::Storage("locked".into()))
        }
        fn get(&self, _: VendorId) -> Result<Option<Vendor>, VendorRepositoryError> {
            Err(VendorRepositoryError::Storage("locked".into()))
        }
        fn save(&mut self, _: &Vendor) -> Result<(), VendorRepositoryError> {
            Err(VendorRepositoryError::Storage("locked".into()))
        }
        fn remove(&mut self, _: VendorId) -> Result<(), VendorRepositoryError> {
            Err(VendorRepositoryError::Storage("locked".into()))
        }
        fn list(&self) -> Result<Vec<Vendor>, VendorRepositoryError> {
            Err(VendorRepositoryError::Storage("locked".into()))
        }
    }

    fn named(name: &str) -> VendorDetails {
        VendorDetails {
            name: name.into(),
            ..VendorDetails::default()
        }
    }

    fn duplicate<T>() -> Result<T, AppError> {
        Err(AppError::Expenses(ExpensesError::DuplicateVendorName))
    }

    fn name_of(vendors: &Vendors, id: VendorId) -> String {
        vendors.0[&id].name().to_owned()
    }

    #[test]
    fn inv_e2_a_name_differing_only_in_case_and_spaces_is_refused_and_nothing_saved() {
        let mut vendors = Vendors::default();
        add_vendor(&mut vendors, named("Acme Plumbing")).unwrap();

        assert_eq!(
            add_vendor(&mut vendors, named("acme plumbing ")),
            duplicate()
        );
        assert_eq!(vendors.0.len(), 1);
    }

    #[test]
    fn inv_e2_renaming_onto_another_vendors_name_in_other_case_is_refused() {
        let mut vendors = Vendors::default();
        add_vendor(&mut vendors, named("Acme Plumbing")).unwrap();
        let other = add_vendor(&mut vendors, named("Invented Roofing")).unwrap();

        assert_eq!(
            edit_vendor(&mut vendors, other, named(" ACME PLUMBING")),
            duplicate()
        );
        assert_eq!(name_of(&vendors, other), "Invented Roofing");
    }

    #[test]
    fn inv_e2_non_ascii_names_are_compared_ignoring_case() {
        let mut vendors = Vendors::default();
        add_vendor(&mut vendors, named("ÖLTANK")).unwrap();

        assert_eq!(add_vendor(&mut vendors, named("öltank")), duplicate());
    }

    #[test]
    fn inv_e2_a_hidden_vendors_name_is_still_taken() {
        let mut vendors = Vendors::default();
        let gone = add_vendor(&mut vendors, named("Acme Plumbing")).unwrap();
        set_vendor_hidden(&mut vendors, gone, true).unwrap();

        assert_eq!(
            add_vendor(&mut vendors, named("ACME plumbing")),
            duplicate()
        );
        let other = add_vendor(&mut vendors, named("Invented Roofing")).unwrap();
        assert_eq!(
            edit_vendor(&mut vendors, other, named("acme plumbing")),
            duplicate()
        );
    }

    #[test]
    fn inv_e2_renaming_a_vendor_to_its_own_name_in_other_case_is_accepted() {
        let mut vendors = Vendors::default();
        let id = add_vendor(&mut vendors, named("Acme Plumbing")).unwrap();

        edit_vendor(&mut vendors, id, named(" ACME plumbing ")).unwrap();

        assert_eq!(vendors.0.len(), 1);
        assert_eq!(name_of(&vendors, id), "ACME plumbing");
    }

    #[test]
    fn a_rename_keeps_the_vendor_id_and_its_other_details() {
        let mut vendors = Vendors::default();
        let id = add_vendor(
            &mut vendors,
            VendorDetails {
                phone: Some("000-0000000".into()),
                ..named("Acme Plumbing")
            },
        )
        .unwrap();

        edit_vendor(
            &mut vendors,
            id,
            VendorDetails {
                phone: Some("000-0000000".into()),
                ..named("Acme Plumbing and Heating")
            },
        )
        .unwrap();

        assert_eq!(name_of(&vendors, id), "Acme Plumbing and Heating");
        assert_eq!(vendors.0[&id].phone(), Some("000-0000000"));
    }

    #[test]
    fn hiding_and_unhiding_flips_only_the_hidden_flag() {
        let mut vendors = Vendors::default();
        let id = add_vendor(&mut vendors, named("Acme Plumbing")).unwrap();

        set_vendor_hidden(&mut vendors, id, true).unwrap();
        assert!(vendors.0[&id].is_hidden());
        set_vendor_hidden(&mut vendors, id, false).unwrap();
        assert!(!vendors.0[&id].is_hidden());
        assert_eq!(name_of(&vendors, id), "Acme Plumbing");
    }

    #[test]
    fn editing_or_hiding_an_unknown_vendor_is_refused() {
        let mut vendors = Vendors::default();
        let missing = VendorId::from_raw(41);

        assert_eq!(
            edit_vendor(&mut vendors, missing, named("Acme Plumbing")),
            Err(AppError::VendorNotFound(missing))
        );
        assert_eq!(
            set_vendor_hidden(&mut vendors, missing, true),
            Err(AppError::VendorNotFound(missing))
        );
    }

    #[test]
    fn an_invalid_vendor_is_refused_before_it_is_saved() {
        let mut vendors = Vendors::default();

        assert_eq!(
            add_vendor(&mut vendors, named(" ")),
            Err(AppError::Expenses(ExpensesError::EmptyVendorName))
        );
        assert!(vendors.0.is_empty());
    }

    #[test]
    fn a_storage_fault_surfaces_as_a_storage_error() {
        let broken: &mut dyn VendorRepository = &mut BrokenVendors;

        assert_eq!(
            add_vendor(broken, named("Acme Plumbing")),
            Err(AppError::Storage("locked".into()))
        );
        assert_eq!(
            set_vendor_hidden(broken, VendorId::from_raw(1), true),
            Err(AppError::Storage("locked".into()))
        );
    }
}
