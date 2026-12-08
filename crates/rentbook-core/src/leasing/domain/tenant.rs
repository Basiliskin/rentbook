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
        Ok(Self {
            id,
            details: normalized(details)?,
        })
    }

    pub fn restore(parts: TenantParts) -> Result<Self, LeasingError> {
        Self::new(parts.id, parts.details)
    }

    pub fn edit(&mut self, details: TenantDetails) -> Result<(), LeasingError> {
        self.details = normalized(details)?;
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
}
