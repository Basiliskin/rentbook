use std::collections::BTreeMap;

use time::Date;

use crate::billing::domain::LeaseTracking;
use crate::shared::{LeaseId, Money};

use super::ports::{LeaseTrackingRepository, LeaseTrackingRepositoryError};

#[derive(Debug, Default)]
pub(crate) struct FakeLeaseTracking(pub BTreeMap<LeaseId, LeaseTracking>);

impl FakeLeaseTracking {
    pub fn holding(lease_ids: impl IntoIterator<Item = LeaseId>) -> Self {
        Self(
            lease_ids
                .into_iter()
                .map(|id| (id, LeaseTracking::Held))
                .collect(),
        )
    }
}

impl LeaseTrackingRepository for FakeLeaseTracking {
    fn get(
        &self,
        lease_id: LeaseId,
    ) -> Result<Option<LeaseTracking>, LeaseTrackingRepositoryError> {
        Ok(self.0.get(&lease_id).copied())
    }

    fn put(
        &mut self,
        lease_id: LeaseId,
        tracking: LeaseTracking,
    ) -> Result<(), LeaseTrackingRepositoryError> {
        self.0.insert(lease_id, tracking);
        Ok(())
    }

    fn remove(&mut self, lease_id: LeaseId) -> Result<(), LeaseTrackingRepositoryError> {
        self.0.remove(&lease_id);
        Ok(())
    }

    fn held_lease_ids(&self) -> Result<Vec<LeaseId>, LeaseTrackingRepositoryError> {
        Ok(self
            .0
            .iter()
            .filter(|(_, tracking)| **tracking == LeaseTracking::Held)
            .map(|(id, _)| *id)
            .collect())
    }

    fn pending_opening_balances(
        &self,
    ) -> Result<Vec<(LeaseId, Date, Money)>, LeaseTrackingRepositoryError> {
        Ok(self
            .0
            .iter()
            .filter_map(|(id, tracking)| match *tracking {
                LeaseTracking::Pending {
                    tracking_start,
                    opening_balance,
                } => Some((*id, tracking_start, opening_balance)),
                LeaseTracking::Held => None,
            })
            .collect())
    }
}
