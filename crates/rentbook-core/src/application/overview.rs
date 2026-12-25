use std::collections::{BTreeMap, BTreeSet};

use time::Date;

use crate::application::AppError;
use crate::billing::domain::BillingError;
use crate::leasing::application::{LeaseRepository, TenantRepository};
use crate::leasing::domain::{ending_soon, Lease, LeaseStatus, Tenant};
use crate::properties::application::PropertyRepository;
use crate::properties::domain::PropertyAddress;
use crate::shared::{Currency, LeaseId, Money, PropertyId, TenantId, UnitId};

/// The landlord's figures and to-dos as of one day. Only Active leases, holdover included,
/// count toward rent and occupancy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverviewSummary {
    pub monthly_rent: Money,
    pub occupied_units: usize,
    pub total_units: usize,
    pub property_count: usize,
    pub tenant_count: usize,
    pub attention: Vec<AttentionItem>,
}

/// Something the landlord should look at. Display only: building one never changes a lease.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttentionItem {
    AddressNeedsReview {
        property_id: PropertyId,
        address_label: String,
    },
    Holdover {
        lease_id: LeaseId,
        unit_label: String,
        address_label: String,
        tenant_names: Vec<String>,
    },
    EndingSoon {
        lease_id: LeaseId,
        unit_label: String,
        address_label: String,
        tenant_names: Vec<String>,
        days_left: i64,
        notice_deadline: Option<Date>,
        days_to_notice_deadline: Option<i64>,
    },
    DraftToSign {
        lease_id: LeaseId,
        unit_label: String,
        address_label: String,
        tenant_names: Vec<String>,
    },
}

struct UnitPlace {
    unit_label: String,
    address_label: String,
}

/// Attention items come holdover first, then addresses to review, then Ending soon leases
/// (soonest term end first), then drafts; ids break ties. A holdover is listed only as
/// Holdover. A lease whose unit or tenant is
/// unknown fails the whole summary, so nothing is silently left off.
pub fn overview_summary(
    properties: &dyn PropertyRepository,
    tenants: &dyn TenantRepository,
    leases: &dyn LeaseRepository,
    currency: Currency,
    today: Date,
) -> Result<OverviewSummary, AppError> {
    let properties = properties.all()?;
    let tenants: BTreeMap<TenantId, Tenant> = tenants
        .all()?
        .into_iter()
        .map(|tenant| (tenant.id(), tenant))
        .collect();
    let mut leases = leases.all()?;
    leases.sort_by_key(Lease::id);

    let mut places = BTreeMap::new();
    let mut review = Vec::new();
    for property in &properties {
        let address_label = address_label(property.address());
        for unit in property.units() {
            places.insert(
                unit.id(),
                UnitPlace {
                    unit_label: unit.label().to_owned(),
                    address_label: address_label.clone(),
                },
            );
        }
        if property.address().needs_review() {
            review.push((
                property.id(),
                AttentionItem::AddressNeedsReview {
                    property_id: property.id(),
                    address_label,
                },
            ));
        }
    }
    review.sort_by_key(|(id, _)| *id);

    let mut monthly_rent = Money::zero(currency);
    let mut occupied = BTreeSet::new();
    let mut holdovers = Vec::new();
    let mut ending_soon_items = Vec::new();
    let mut drafts = Vec::new();
    for lease in &leases {
        match lease.status() {
            LeaseStatus::Active => {
                let place = place_of(&places, lease.unit_id())?;
                monthly_rent = monthly_rent
                    .checked_add(lease.rent_on(today))
                    .map_err(BillingError::from)?;
                occupied.insert(lease.unit_id());
                if lease.is_holdover(today) {
                    let (unit_label, address_label, tenant_names) = labels(place, lease, &tenants)?;
                    holdovers.push(AttentionItem::Holdover {
                        lease_id: lease.id(),
                        unit_label,
                        address_label,
                        tenant_names,
                    });
                } else if let Some(flag) = ending_soon(lease, &leases, today) {
                    let (unit_label, address_label, tenant_names) = labels(place, lease, &tenants)?;
                    ending_soon_items.push((
                        flag.days_to_term_end,
                        AttentionItem::EndingSoon {
                            lease_id: lease.id(),
                            unit_label,
                            address_label,
                            tenant_names,
                            days_left: flag.days_to_term_end,
                            notice_deadline: flag.notice_deadline,
                            days_to_notice_deadline: flag.days_to_notice_deadline,
                        },
                    ));
                }
            }
            LeaseStatus::Draft => {
                let place = place_of(&places, lease.unit_id())?;
                let (unit_label, address_label, tenant_names) = labels(place, lease, &tenants)?;
                drafts.push(AttentionItem::DraftToSign {
                    lease_id: lease.id(),
                    unit_label,
                    address_label,
                    tenant_names,
                });
            }
            LeaseStatus::Signed | LeaseStatus::Ended => {}
        }
    }
    ending_soon_items.sort_by_key(|(days_left, _)| *days_left);

    let mut attention = holdovers;
    attention.extend(review.into_iter().map(|(_, item)| item));
    attention.extend(ending_soon_items.into_iter().map(|(_, item)| item));
    attention.extend(drafts);

    Ok(OverviewSummary {
        monthly_rent,
        occupied_units: occupied.len(),
        total_units: places.len(),
        property_count: properties.len(),
        tenant_count: tenants.len(),
        attention,
    })
}

fn place_of(places: &BTreeMap<UnitId, UnitPlace>, unit_id: UnitId) -> Result<&UnitPlace, AppError> {
    places.get(&unit_id).ok_or(AppError::UnitNotFound(unit_id))
}

fn labels(
    place: &UnitPlace,
    lease: &Lease,
    tenants: &BTreeMap<TenantId, Tenant>,
) -> Result<(String, String, Vec<String>), AppError> {
    let tenant_names = lease
        .tenant_ids()
        .iter()
        .map(|id| {
            tenants
                .get(id)
                .map(|tenant| tenant.display_name().to_owned())
                .ok_or(AppError::TenantNotFound(*id))
        })
        .collect::<Result<_, _>>()?;
    Ok((
        place.unit_label.clone(),
        place.address_label.clone(),
        tenant_names,
    ))
}

/// "street house-number, city"; an address migrated without a street shows its first
/// preserved line instead.
pub fn address_label(address: &PropertyAddress) -> String {
    if address.street().is_empty() {
        return address
            .preserved_lines()
            .first()
            .cloned()
            .unwrap_or_else(|| address.city().to_owned());
    }
    match address.house_number() {
        Some(number) => format!("{} {}, {}", address.street(), number, address.city()),
        None => format!("{}, {}", address.street(), address.city()),
    }
}
