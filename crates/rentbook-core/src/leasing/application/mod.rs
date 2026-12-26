//! Leasing application layer: the ports Leasing owns and the use cases that drive a lease.

mod lease_activator;
mod lease_terms_query;
mod ports;
mod use_cases;

pub use lease_activator::{activate_due_leases, ActivationOutcome};
pub use lease_terms_query::{
    DepositTerms, LeaseStanding, LeaseTermsQuery, LeaseToPost, RepositoryLeaseTerms,
    SettlementStart,
};
pub use ports::{LeaseRepository, LeaseRepositoryError, TenantRepository, TenantRepositoryError};
pub use use_cases::{
    add_tenant, cancel_lease, change_rent, discard_lease, draft_lease, draft_renewal, edit_tenant,
    end_lease, set_notice_period, sign_lease,
};
