use rentbook_core::application::contract::InMemoryTenants;
use rentbook_core::application::{overview_summary, AppError, AttentionItem, OverviewSummary};
use rentbook_core::billing::domain::BillingError;
use rentbook_core::leasing::application::{LeaseRepository, LeaseRepositoryError};
use rentbook_core::leasing::domain::{EndReason, Lease, LeaseParts, LeaseStatus};
use rentbook_core::properties::application::{PropertyRepository, PropertyRepositoryError};
use rentbook_core::properties::domain::{
    Property, PropertyAddressParts, PropertyParts, UnitParts, UnitSpecs,
};
use rentbook_core::shared::{
    Currency, DateRange, LeaseId, Money, MoneyError, PropertyId, RentPeriod, TenantId, UnitId,
};
use time::macros::date;
use time::Date;

const TODAY: Date = date!(2026 - 05 - 10);

/// Hands records back in the order they were added, so the summary must do its own ordering.
#[derive(Default)]
struct Leases(Vec<Lease>);

impl LeaseRepository for Leases {
    fn get(&self, id: LeaseId) -> Result<Option<Lease>, LeaseRepositoryError> {
        Ok(self.0.iter().find(|lease| lease.id() == id).cloned())
    }
    fn insert(&mut self, lease: Lease) -> Result<(), LeaseRepositoryError> {
        self.0.push(lease);
        Ok(())
    }
    fn save(&mut self, lease: Lease) -> Result<(), LeaseRepositoryError> {
        self.0.retain(|stored| stored.id() != lease.id());
        self.0.push(lease);
        Ok(())
    }
    fn remove(&mut self, id: LeaseId) -> Result<(), LeaseRepositoryError> {
        self.0.retain(|stored| stored.id() != id);
        Ok(())
    }
    fn leases_on_unit(&self, unit_id: UnitId) -> Result<Vec<Lease>, LeaseRepositoryError> {
        Ok(self
            .0
            .iter()
            .filter(|lease| lease.unit_id() == unit_id)
            .cloned()
            .collect())
    }
    fn all(&self) -> Result<Vec<Lease>, LeaseRepositoryError> {
        Ok(self.0.clone())
    }
    fn next_id(&self) -> Result<LeaseId, LeaseRepositoryError> {
        let highest = self.0.iter().map(|lease| lease.id().raw()).max();
        Ok(LeaseId::from_raw(highest.unwrap_or(0) + 1))
    }
}

#[derive(Default)]
struct Properties(Vec<Property>);

impl PropertyRepository for Properties {
    fn get(&self, id: PropertyId) -> Result<Option<Property>, PropertyRepositoryError> {
        Ok(self.0.iter().find(|property| property.id() == id).cloned())
    }
    fn insert(&mut self, property: Property) -> Result<(), PropertyRepositoryError> {
        self.0.push(property);
        Ok(())
    }
    fn save(&mut self, property: Property) -> Result<(), PropertyRepositoryError> {
        self.0.retain(|stored| stored.id() != property.id());
        self.0.push(property);
        Ok(())
    }
    fn all(&self) -> Result<Vec<Property>, PropertyRepositoryError> {
        Ok(self.0.clone())
    }
    fn property_with_unit(
        &self,
        unit_id: UnitId,
    ) -> Result<Option<Property>, PropertyRepositoryError> {
        Ok(self
            .0
            .iter()
            .find(|property| property.unit(unit_id).is_some())
            .cloned())
    }
    fn next_property_id(&self) -> Result<PropertyId, PropertyRepositoryError> {
        let highest = self.0.iter().map(|property| property.id().raw()).max();
        Ok(PropertyId::from_raw(highest.unwrap_or(0) + 1))
    }
    fn next_unit_id(&self) -> Result<UnitId, PropertyRepositoryError> {
        let highest = self
            .0
            .iter()
            .flat_map(|property| property.units())
            .map(|unit| unit.id().raw())
            .max();
        Ok(UnitId::from_raw(highest.unwrap_or(0) + 1))
    }
}

struct Vault {
    properties: Properties,
    tenants: InMemoryTenants,
    leases: Leases,
}

impl Vault {
    fn empty() -> Self {
        Self {
            properties: Properties::default(),
            tenants: InMemoryTenants::default(),
            leases: Leases::default(),
        }
    }

    /// Two properties: 1 holds units 11 and 12, 2 holds unit 21. Tenants 1, 2 and 3.
    fn standard() -> Self {
        Self {
            properties: Properties(vec![
                property(
                    1,
                    address("Herzl", Some("12"), "Haifa"),
                    &[(11, "Apt 1"), (12, "Apt 2")],
                ),
                property(
                    2,
                    address("Ben Yehuda", None, "Tel Aviv"),
                    &[(21, "Ground")],
                ),
            ]),
            tenants: InMemoryTenants::with_ids([tenant(1), tenant(2), tenant(3)]),
            leases: Leases::default(),
        }
    }

    fn with(mut self, lease: Lease) -> Self {
        self.leases.0.push(lease);
        self
    }

    fn summary_on(&self, today: Date) -> Result<OverviewSummary, AppError> {
        overview_summary(&self.properties, &self.tenants, &self.leases, ils(), today)
    }

    fn summary(&self) -> Result<OverviewSummary, AppError> {
        self.summary_on(TODAY)
    }
}

fn ils() -> Currency {
    Currency::new("ILS").unwrap()
}

fn shekels(minor: i64) -> Money {
    Money::new(minor, ils(), ils()).unwrap()
}

fn tenant(raw: u64) -> TenantId {
    TenantId::from_raw(raw)
}

fn address(street: &str, house_number: Option<&str>, city: &str) -> PropertyAddressParts {
    PropertyAddressParts {
        street: street.into(),
        house_number: house_number.map(Into::into),
        city: city.into(),
        postal_code: None,
        country: "IL".into(),
        needs_review: false,
        preserved_lines: Vec::new(),
    }
}

fn needs_review(lines: &[&str]) -> PropertyAddressParts {
    PropertyAddressParts {
        street: String::new(),
        house_number: None,
        city: String::new(),
        postal_code: None,
        country: "IL".into(),
        needs_review: true,
        preserved_lines: lines.iter().map(|line| (*line).into()).collect(),
    }
}

fn property(raw: u64, address: PropertyAddressParts, units: &[(u64, &str)]) -> Property {
    Property::restore(PropertyParts {
        id: PropertyId::from_raw(raw),
        address,
        units: units
            .iter()
            .map(|(id, label)| UnitParts {
                id: UnitId::from_raw(*id),
                label: (*label).into(),
                specs: UnitSpecs::default(),
            })
            .collect(),
    })
    .unwrap()
}

struct LeaseSpec {
    id: u64,
    unit: u64,
    tenants: Vec<u64>,
    start: Date,
    end: Date,
    rents: Vec<(String, i64)>,
    status: LeaseStatus,
    end_reason: Option<EndReason>,
}

impl LeaseSpec {
    fn active(id: u64, unit: u64, start: Date, end: Date, rent: i64) -> Self {
        Self {
            id,
            unit,
            tenants: vec![1],
            start,
            end,
            rents: vec![(
                format!("{:04}-{:02}", start.year(), u8::from(start.month())),
                rent,
            )],
            status: LeaseStatus::Active,
            end_reason: None,
        }
    }

    fn status(mut self, status: LeaseStatus) -> Self {
        self.status = status;
        self
    }

    fn tenants(mut self, tenants: &[u64]) -> Self {
        self.tenants = tenants.to_vec();
        self
    }

    fn rent_change(mut self, from: &str, rent: i64) -> Self {
        self.rents.push((from.into(), rent));
        self
    }

    fn ended(mut self, reason: EndReason) -> Self {
        self.status = LeaseStatus::Ended;
        self.end_reason = Some(reason);
        self
    }

    fn build(self) -> Lease {
        let actual_end = match self.end_reason {
            Some(EndReason::Cancelled) | None => None,
            Some(_) => Some(self.end),
        };
        Lease::restore(LeaseParts {
            id: LeaseId::from_raw(self.id),
            unit_id: UnitId::from_raw(self.unit),
            tenant_ids: self.tenants.into_iter().map(tenant).collect(),
            term: DateRange::new(self.start, self.end).unwrap(),
            rent_schedule: self
                .rents
                .into_iter()
                .map(|(period, minor)| (RentPeriod::parse(&period).unwrap(), shekels(minor)))
                .collect(),
            due_day: 1,
            deposit: shekels(0),
            status: self.status,
            end_reason: self.end_reason,
            actual_end,
            renewed_from_id: None,
        })
        .unwrap()
    }
}

/// An Active lease on `unit` running a year, well clear of the ending-soon window.
fn running(id: u64, unit: u64, rent: i64) -> Lease {
    LeaseSpec::active(id, unit, date!(2026 - 01 - 01), date!(2026 - 12 - 31), rent).build()
}

fn ending_on(id: u64, unit: u64, end: Date) -> Lease {
    LeaseSpec::active(id, unit, date!(2026 - 01 - 01), end, 400_000).build()
}

fn draft(id: u64, unit: u64) -> Lease {
    LeaseSpec::active(
        id,
        unit,
        date!(2026 - 07 - 01),
        date!(2027 - 06 - 30),
        400_000,
    )
    .status(LeaseStatus::Draft)
    .build()
}

fn kinds(summary: &OverviewSummary) -> Vec<(&'static str, u64)> {
    summary
        .attention
        .iter()
        .map(|item| match item {
            AttentionItem::Holdover { lease_id, .. } => ("holdover", lease_id.raw()),
            AttentionItem::AddressNeedsReview { property_id, .. } => {
                ("needs-review", property_id.raw())
            }
            AttentionItem::EndingSoon { lease_id, .. } => ("ending-soon", lease_id.raw()),
            AttentionItem::DraftToSign { lease_id, .. } => ("draft", lease_id.raw()),
        })
        .collect()
}

#[test]
fn inv_l9_rent_on_follows_the_schedule_and_falls_back_to_the_first_rent() {
    let lease = LeaseSpec::active(1, 11, date!(2026 - 01 - 15), date!(2026 - 12 - 31), 400_000)
        .rent_change("2026-07", 420_000)
        .build();

    assert_eq!(lease.rent_on(date!(2026 - 03 - 10)), shekels(400_000));
    assert_eq!(lease.rent_on(date!(2026 - 08 - 01)), shekels(420_000));
    assert_eq!(lease.rent_on(date!(2025 - 12 - 20)), shekels(400_000));
    assert!(lease.is_holdover(date!(2027 - 02 - 01)));
    assert_eq!(lease.rent_on(date!(2027 - 02 - 01)), shekels(420_000));
}

#[test]
fn inv_l10_empty_vault_reports_zero_in_the_installation_currency() {
    let usd = Currency::new("USD").unwrap();
    let vault = Vault::empty();

    let summary =
        overview_summary(&vault.properties, &vault.tenants, &vault.leases, usd, TODAY).unwrap();

    assert_eq!(
        summary,
        OverviewSummary {
            monthly_rent: Money::zero(usd),
            occupied_units: 0,
            total_units: 0,
            property_count: 0,
            tenant_count: 0,
            attention: Vec::new(),
        }
    );
}

#[test]
fn inv_l10_counts_properties_tenants_and_units_across_every_property() {
    let summary = Vault::standard().summary().unwrap();

    assert_eq!(summary.property_count, 2);
    assert_eq!(summary.tenant_count, 3);
    assert_eq!(summary.total_units, 3);
    assert_eq!(summary.occupied_units, 0);
}

#[test]
fn inv_l11_monthly_rent_adds_todays_rent_of_every_active_lease_including_holdover() {
    let changed = LeaseSpec::active(1, 11, date!(2026 - 01 - 01), date!(2026 - 12 - 31), 400_000)
        .rent_change("2026-05", 410_000)
        .build();
    let holdover = ending_on(2, 21, date!(2026 - 03 - 31));
    let vault = Vault::standard().with(changed).with(holdover);

    let summary = vault.summary().unwrap();

    assert_eq!(summary.monthly_rent, shekels(810_000));
    assert_eq!(summary.occupied_units, 2);
}

#[test]
fn inv_l11_draft_signed_ended_and_cancelled_leases_add_no_rent_and_occupy_nothing() {
    let signed_past_start =
        LeaseSpec::active(1, 11, date!(2026 - 04 - 01), date!(2027 - 03 - 31), 400_000)
            .status(LeaseStatus::Signed)
            .build();
    let ended = LeaseSpec::active(2, 12, date!(2025 - 01 - 01), date!(2025 - 12 - 31), 400_000)
        .ended(EndReason::MovedOut)
        .build();
    let cancelled = LeaseSpec::active(3, 21, date!(2026 - 06 - 01), date!(2027 - 05 - 31), 400_000)
        .ended(EndReason::Cancelled)
        .build();
    let vault = Vault::standard()
        .with(signed_past_start)
        .with(ended)
        .with(cancelled)
        .with(draft(4, 21));

    let summary = vault.summary().unwrap();

    assert_eq!(summary.monthly_rent, shekels(0));
    assert_eq!(summary.occupied_units, 0);
    assert_eq!(
        vault
            .leases
            .get(LeaseId::from_raw(1))
            .unwrap()
            .unwrap()
            .status(),
        LeaseStatus::Signed
    );
}

#[test]
fn inv_l11_occupied_units_counts_distinct_units_not_leases() {
    let vault = Vault::standard()
        .with(running(1, 11, 400_000))
        .with(running(2, 11, 300_000))
        .with(ending_on(3, 21, date!(2026 - 02 - 28)));

    let summary = vault.summary().unwrap();

    assert_eq!(summary.occupied_units, 2);
    assert_eq!(summary.total_units, 3);
    assert_eq!(summary.monthly_rent, shekels(1_100_000));
}

#[test]
fn inv_l11_rent_overflow_fails_the_summary_as_a_money_error() {
    let vault = Vault::standard()
        .with(running(1, 11, i64::MAX))
        .with(running(2, 12, 1));

    assert_eq!(
        vault.summary(),
        Err(AppError::Billing(BillingError::Money(MoneyError::Overflow)))
    );
}

#[test]
fn inv_l12_ending_soon_covers_today_through_day_60_and_not_day_61() {
    let vault = Vault::standard()
        .with(ending_on(1, 11, date!(2026 - 07 - 09)))
        .with(ending_on(2, 12, date!(2026 - 07 - 10)))
        .with(ending_on(3, 21, TODAY));

    let summary = vault.summary().unwrap();

    let ending: Vec<(u64, i64)> = summary
        .attention
        .iter()
        .filter_map(|item| match item {
            AttentionItem::EndingSoon {
                lease_id,
                days_left,
                ..
            } => Some((lease_id.raw(), *days_left)),
            _ => None,
        })
        .collect();
    assert_eq!(ending, vec![(3, 0), (1, 60)]);
}

#[test]
fn inv_l12_holdover_is_listed_once_and_never_as_ending_soon() {
    let vault = Vault::standard().with(ending_on(1, 11, date!(2026 - 05 - 09)));

    let summary = vault.summary().unwrap();

    assert_eq!(kinds(&summary), vec![("holdover", 1)]);
    assert_eq!(
        vault
            .leases
            .get(LeaseId::from_raw(1))
            .unwrap()
            .unwrap()
            .status(),
        LeaseStatus::Active
    );
}

#[test]
fn inv_l12_signed_lease_ending_within_60_days_is_not_ending_soon() {
    let signed = LeaseSpec::active(1, 11, date!(2026 - 05 - 20), date!(2026 - 06 - 30), 400_000)
        .status(LeaseStatus::Signed)
        .build();

    let summary = Vault::standard().with(signed).summary().unwrap();

    assert_eq!(summary.attention, Vec::new());
}

#[test]
fn inv_l13_attention_comes_holdover_then_review_then_ending_soonest_first_then_draft() {
    let mut vault = Vault::standard()
        .with(draft(5, 21))
        .with(ending_on(4, 12, date!(2026 - 06 - 30)))
        .with(ending_on(3, 21, date!(2026 - 05 - 20)))
        .with(ending_on(2, 11, date!(2026 - 04 - 30)));
    vault
        .properties
        .0
        .push(property(3, needs_review(&["Old line"]), &[]));

    let summary = vault.summary().unwrap();

    assert_eq!(
        kinds(&summary),
        vec![
            ("holdover", 2),
            ("needs-review", 3),
            ("ending-soon", 3),
            ("ending-soon", 4),
            ("draft", 5),
        ]
    );
}

#[test]
fn inv_l13_items_of_one_kind_come_in_id_order_whatever_order_they_are_stored_in() {
    let mut vault = Vault::standard()
        .with(draft(7, 21))
        .with(draft(3, 11))
        .with(ending_on(9, 12, date!(2026 - 06 - 01)))
        .with(ending_on(8, 21, date!(2026 - 06 - 01)));
    vault
        .properties
        .0
        .push(property(6, needs_review(&["B"]), &[]));
    vault
        .properties
        .0
        .push(property(4, needs_review(&["A"]), &[]));

    let summary = vault.summary().unwrap();

    assert_eq!(
        kinds(&summary),
        vec![
            ("needs-review", 4),
            ("needs-review", 6),
            ("ending-soon", 8),
            ("ending-soon", 9),
            ("draft", 3),
            ("draft", 7),
        ]
    );
}

#[test]
fn inv_l14_labels_use_street_number_and_city_and_keep_tenant_order() {
    let vault = Vault::standard()
        .with(
            LeaseSpec::active(1, 12, date!(2026 - 07 - 01), date!(2027 - 06 - 30), 400_000)
                .status(LeaseStatus::Draft)
                .tenants(&[3, 1])
                .build(),
        )
        .with(draft(2, 21));

    let summary = vault.summary().unwrap();

    assert_eq!(
        summary.attention,
        vec![
            AttentionItem::DraftToSign {
                lease_id: LeaseId::from_raw(1),
                unit_label: "Apt 2".into(),
                address_label: "Herzl 12, Haifa".into(),
                tenant_names: vec!["Tenant 3".into(), "Tenant 1".into()],
            },
            AttentionItem::DraftToSign {
                lease_id: LeaseId::from_raw(2),
                unit_label: "Ground".into(),
                address_label: "Ben Yehuda, Tel Aviv".into(),
                tenant_names: vec!["Tenant 1".into()],
            },
        ]
    );
}

#[test]
fn inv_l14_address_without_a_street_shows_its_first_preserved_line() {
    let mut vault = Vault::empty();
    vault.properties.0.push(property(
        1,
        needs_review(&["Rehov Herzl 12 apt 3", "Haifa"]),
        &[(11, "Apt 3")],
    ));
    vault.tenants = InMemoryTenants::with_ids([tenant(1)]);
    let vault = vault.with(draft(1, 11));

    let summary = vault.summary().unwrap();

    assert_eq!(
        summary.attention,
        vec![
            AttentionItem::AddressNeedsReview {
                property_id: PropertyId::from_raw(1),
                address_label: "Rehov Herzl 12 apt 3".into(),
            },
            AttentionItem::DraftToSign {
                lease_id: LeaseId::from_raw(1),
                unit_label: "Apt 3".into(),
                address_label: "Rehov Herzl 12 apt 3".into(),
                tenant_names: vec!["Tenant 1".into()],
            },
        ]
    );
}

#[test]
fn inv_l14_lease_on_an_unknown_unit_fails_the_whole_summary() {
    let vault = Vault::standard().with(running(1, 99, 400_000));

    assert_eq!(
        vault.summary(),
        Err(AppError::UnitNotFound(UnitId::from_raw(99)))
    );
}

#[test]
fn inv_l14_lease_with_an_unknown_tenant_fails_the_whole_summary() {
    let lease = LeaseSpec::active(1, 11, date!(2026 - 07 - 01), date!(2027 - 06 - 30), 400_000)
        .status(LeaseStatus::Draft)
        .tenants(&[1, 42])
        .build();

    assert_eq!(
        Vault::standard().with(lease).summary(),
        Err(AppError::TenantNotFound(tenant(42)))
    );
}
