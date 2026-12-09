use crate::shared::TenantId;

use super::errors::LeasingError;

/// What the landlord records about a tenant. Deliberately no government ID number.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TenantDetails {
    pub display_name: String,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub notes: Option<String>,
}

/// Every value of a stored tenant, as `Tenant::restore` takes it back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TenantParts {
    pub id: TenantId,
    pub details: TenantDetails,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tenant {
    id: TenantId,
    details: TenantDetails,
}

impl Tenant {
    pub fn new(id: TenantId, details: TenantDetails) -> Result<Self, LeasingError> {
        let details = normalized(details)?;
        check_email(&details.email)?;
        Ok(Self { id, details })
    }

    /// Stored emails are not re-checked, so tenants saved before the email rule still load.
    pub fn restore(parts: TenantParts) -> Result<Self, LeasingError> {
        Ok(Self {
            id: parts.id,
            details: normalized(parts.details)?,
        })
    }

    pub fn edit(&mut self, details: TenantDetails) -> Result<(), LeasingError> {
        let details = normalized(details)?;
        check_email(&details.email)?;
        self.details = details;
        Ok(())
    }

    pub fn id(&self) -> TenantId {
        self.id
    }

    pub fn display_name(&self) -> &str {
        &self.details.display_name
    }

    pub fn phone(&self) -> Option<&str> {
        self.details.phone.as_deref()
    }

    pub fn email(&self) -> Option<&str> {
        self.details.email.as_deref()
    }

    pub fn notes(&self) -> Option<&str> {
        self.details.notes.as_deref()
    }

    pub fn into_parts(self) -> TenantParts {
        TenantParts {
            id: self.id,
            details: self.details,
        }
    }
}

fn normalized(details: TenantDetails) -> Result<TenantDetails, LeasingError> {
    let display_name = details.display_name.trim();
    if display_name.is_empty() {
        return Err(LeasingError::EmptyTenantName);
    }
    Ok(TenantDetails {
        display_name: display_name.to_owned(),
        phone: optional(details.phone),
        email: optional(details.email),
        notes: optional(details.notes),
    })
}

fn check_email(email: &Option<String>) -> Result<(), LeasingError> {
    match email {
        Some(address) if !is_plausible_email(address) => Err(LeasingError::InvalidTenantEmail),
        _ => Ok(()),
    }
}

fn is_plausible_email(address: &str) -> bool {
    if address.chars().any(char::is_whitespace) {
        return false;
    }
    let Some((local, domain)) = address.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && !domain.contains('@')
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
}

fn optional(value: Option<String>) -> Option<String> {
    value
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(display_name: &str) -> TenantDetails {
        TenantDetails {
            display_name: display_name.into(),
            ..TenantDetails::default()
        }
    }

    fn tenant_id() -> TenantId {
        TenantId::from_raw(7)
    }

    #[test]
    fn a_blank_or_whitespace_name_is_refused_on_create_edit_and_restore() {
        let mut tenant = Tenant::new(tenant_id(), named("Dana Levi")).unwrap();

        for blank in ["", "   "] {
            assert_eq!(
                Tenant::new(tenant_id(), named(blank)),
                Err(LeasingError::EmptyTenantName)
            );
            assert_eq!(
                tenant.edit(named(blank)),
                Err(LeasingError::EmptyTenantName)
            );
            assert_eq!(
                Tenant::restore(TenantParts {
                    id: tenant_id(),
                    details: named(blank),
                }),
                Err(LeasingError::EmptyTenantName)
            );
        }
        assert_eq!(tenant.display_name(), "Dana Levi");
    }

    #[test]
    fn details_are_trimmed_and_blank_optional_fields_are_dropped() {
        let tenant = Tenant::new(
            tenant_id(),
            TenantDetails {
                display_name: "  Dana Levi ".into(),
                phone: Some(" 050-0000000 ".into()),
                email: Some("   ".into()),
                notes: None,
            },
        )
        .unwrap();

        assert_eq!(tenant.display_name(), "Dana Levi");
        assert_eq!(tenant.phone(), Some("050-0000000"));
        assert_eq!(tenant.email(), None);
        assert_eq!(tenant.notes(), None);
    }

    #[test]
    fn restore_round_trips_through_parts() {
        let tenant = Tenant::new(
            tenant_id(),
            TenantDetails {
                display_name: "Dana Levi".into(),
                phone: None,
                email: Some("dana@example.test".into()),
                notes: Some("prefers email".into()),
            },
        )
        .unwrap();

        assert_eq!(Tenant::restore(tenant.clone().into_parts()), Ok(tenant));
    }

    fn with_email(email: &str) -> TenantDetails {
        TenantDetails {
            email: Some(email.into()),
            ..named("Dana Levi")
        }
    }

    const REFUSED_EMAILS: [&str; 7] = [
        "invented-at-example",
        "a@b@example.test",
        "@example.test",
        "a@example",
        "a@.example",
        "a@example.",
        "a b@example.test",
    ];

    #[test]
    fn inv_l8_well_formed_emails_are_accepted_on_create_and_edit() {
        let mut tenant = Tenant::new(tenant_id(), named("Dana Levi")).unwrap();

        for email in ["name@example.test", "a.b+tag@sub.example.test"] {
            let created = Tenant::new(tenant_id(), with_email(email)).unwrap();
            assert_eq!(created.email(), Some(email));
            tenant.edit(with_email(email)).unwrap();
            assert_eq!(tenant.email(), Some(email));
        }
    }

    #[test]
    fn inv_l8_malformed_emails_are_refused_on_create_and_edit() {
        let mut tenant = Tenant::new(tenant_id(), with_email("name@example.test")).unwrap();

        for email in REFUSED_EMAILS {
            assert_eq!(
                Tenant::new(tenant_id(), with_email(email)),
                Err(LeasingError::InvalidTenantEmail),
                "{email}"
            );
            assert_eq!(
                tenant.edit(with_email(email)),
                Err(LeasingError::InvalidTenantEmail),
                "{email}"
            );
        }
        assert_eq!(tenant.email(), Some("name@example.test"));
    }

    #[test]
    fn inv_l8_a_dot_in_the_local_part_does_not_satisfy_the_domain_rule() {
        assert_eq!(
            Tenant::new(tenant_id(), with_email("a.b@example")),
            Err(LeasingError::InvalidTenantEmail)
        );
    }

    #[test]
    fn inv_l8_a_padded_email_is_trimmed_then_accepted() {
        let tenant = Tenant::new(tenant_id(), with_email(" name@example.test ")).unwrap();

        assert_eq!(tenant.email(), Some("name@example.test"));
    }

    #[test]
    fn inv_l8_a_blank_email_means_no_email() {
        let tenant = Tenant::new(tenant_id(), with_email("   ")).unwrap();

        assert_eq!(tenant.email(), None);
    }

    #[test]
    fn inv_l8_restore_loads_a_stored_tenant_with_a_malformed_email() {
        let restored = Tenant::restore(TenantParts {
            id: tenant_id(),
            details: with_email("not-an-email"),
        })
        .unwrap();

        assert_eq!(restored.email(), Some("not-an-email"));
    }

    mod inv_l8_properties {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            #[test]
            fn inv_l8_any_safe_local_at_label_dot_tld_is_accepted(
                local in "[a-z0-9][a-z0-9._+-]{0,15}",
                label in "[a-z0-9][a-z0-9-]{0,15}",
                tld in "[a-z]{2,6}",
            ) {
                let email = format!("{local}@{label}.{tld}");
                let tenant = Tenant::new(tenant_id(), with_email(&email)).unwrap();
                prop_assert_eq!(tenant.email(), Some(email.as_str()));
            }
        }
    }
}
