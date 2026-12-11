use rentbook_core::billing::application::{LeaseTrackingRepository, LeaseTrackingRepositoryError};
use rentbook_core::billing::domain::LeaseTracking;
use rentbook_core::shared::{Currency, LeaseId, Money};
use rusqlite::{params, Connection, OptionalExtension, Row};
use thiserror::Error;
use time::Date;

use crate::mapping::{
    date_from_sql, date_to_sql, id_from_sql, id_to_sql, money_from_sql, money_to_sql, MappingError,
};

const HELD: &str = "HELD";
const PENDING: &str = "PENDING";

#[derive(Debug, Error)]
enum StoreError {
    #[error(transparent)]
    Sql(#[from] rusqlite::Error),
    #[error(transparent)]
    Mapping(#[from] MappingError),
    #[error("unknown lease tracking state {0:?}")]
    UnknownState(String),
    #[error("pending tracking of lease {0} lacks its tracking start or opening balance")]
    IncompletePending(i64),
}

impl From<StoreError> for LeaseTrackingRepositoryError {
    fn from(error: StoreError) -> Self {
        LeaseTrackingRepositoryError::Storage(error.to_string())
    }
}

/// Billing's per-lease tracking records in `billing_lease_tracking` of a borrowed connection.
/// Writing or removing a record never touches the lease's ledger rows.
pub struct SqliteLeaseTrackingRepository<'c> {
    conn: &'c Connection,
    installation: Currency,
}

struct TrackingRow {
    lease_id: i64,
    state: String,
    tracking_start: Option<String>,
    opening_minor: Option<i64>,
    opening_currency: Option<String>,
}

impl TrackingRow {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            lease_id: row.get(0)?,
            state: row.get(1)?,
            tracking_start: row.get(2)?,
            opening_minor: row.get(3)?,
            opening_currency: row.get(4)?,
        })
    }

    fn into_tracking(self, installation: Currency) -> Result<LeaseTracking, StoreError> {
        match (
            self.state.as_str(),
            self.tracking_start,
            self.opening_minor,
            self.opening_currency,
        ) {
            (HELD, ..) => Ok(LeaseTracking::Held),
            (PENDING, Some(start), Some(minor), Some(currency)) => Ok(LeaseTracking::Pending {
                tracking_start: date_from_sql(&start)?,
                opening_balance: money_from_sql(minor, &currency, installation)?,
            }),
            (PENDING, ..) => Err(StoreError::IncompletePending(self.lease_id)),
            (other, ..) => Err(StoreError::UnknownState(other.to_owned())),
        }
    }
}

impl<'c> SqliteLeaseTrackingRepository<'c> {
    pub fn new(conn: &'c Connection, installation: Currency) -> Self {
        Self { conn, installation }
    }

    fn load(&self, lease_id: LeaseId) -> Result<Option<LeaseTracking>, StoreError> {
        let id = id_to_sql(lease_id.raw())?;
        let row = self
            .conn
            .prepare_cached(
                "SELECT lease_id, state, tracking_start, opening_minor, opening_currency \
                 FROM billing_lease_tracking WHERE lease_id = ?1",
            )?
            .query_row([id], TrackingRow::read)
            .optional()?;
        row.map(|row| row.into_tracking(self.installation))
            .transpose()
    }

    fn write(&self, lease_id: LeaseId, tracking: LeaseTracking) -> Result<(), StoreError> {
        let id = id_to_sql(lease_id.raw())?;
        let (state, start, minor, currency) = match tracking {
            LeaseTracking::Held => (HELD, None, None, None),
            LeaseTracking::Pending {
                tracking_start,
                opening_balance,
            } => {
                let amount = money_to_sql(opening_balance, self.installation)?;
                (
                    PENDING,
                    Some(date_to_sql(tracking_start)?),
                    Some(amount.minor()),
                    Some(amount.currency().as_str().to_owned()),
                )
            }
        };
        self.conn
            .prepare_cached(
                "INSERT INTO billing_lease_tracking \
                 (lease_id, state, tracking_start, opening_minor, opening_currency) \
                 VALUES (?1, ?2, ?3, ?4, ?5) \
                 ON CONFLICT (lease_id) DO UPDATE SET state = excluded.state, \
                 tracking_start = excluded.tracking_start, \
                 opening_minor = excluded.opening_minor, \
                 opening_currency = excluded.opening_currency",
            )?
            .execute(params![id, state, start, minor, currency])?;
        Ok(())
    }

    fn delete(&self, lease_id: LeaseId) -> Result<(), StoreError> {
        let id = id_to_sql(lease_id.raw())?;
        self.conn
            .prepare_cached("DELETE FROM billing_lease_tracking WHERE lease_id = ?1")?
            .execute([id])?;
        Ok(())
    }

    fn held(&self) -> Result<Vec<LeaseId>, StoreError> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT lease_id FROM billing_lease_tracking WHERE state = ?1 ORDER BY lease_id",
        )?;
        let ids = stmt
            .query_map([HELD], |row| row.get::<_, i64>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        ids.into_iter()
            .map(|id| Ok(LeaseId::from_raw(id_from_sql(id)?)))
            .collect()
    }

    fn pending(&self) -> Result<Vec<(LeaseId, Date, Money)>, StoreError> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT lease_id, state, tracking_start, opening_minor, opening_currency \
             FROM billing_lease_tracking WHERE state = ?1 ORDER BY lease_id",
        )?;
        let rows = stmt
            .query_map([PENDING], TrackingRow::read)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter()
            .map(|row| {
                let lease_id = LeaseId::from_raw(id_from_sql(row.lease_id)?);
                match row.into_tracking(self.installation)? {
                    LeaseTracking::Pending {
                        tracking_start,
                        opening_balance,
                    } => Ok((lease_id, tracking_start, opening_balance)),
                    LeaseTracking::Held => Err(StoreError::UnknownState(HELD.to_owned())),
                }
            })
            .collect()
    }
}

impl LeaseTrackingRepository for SqliteLeaseTrackingRepository<'_> {
    fn get(
        &self,
        lease_id: LeaseId,
    ) -> Result<Option<LeaseTracking>, LeaseTrackingRepositoryError> {
        Ok(self.load(lease_id)?)
    }

    fn put(
        &mut self,
        lease_id: LeaseId,
        tracking: LeaseTracking,
    ) -> Result<(), LeaseTrackingRepositoryError> {
        Ok(self.write(lease_id, tracking)?)
    }

    fn remove(&mut self, lease_id: LeaseId) -> Result<(), LeaseTrackingRepositoryError> {
        Ok(self.delete(lease_id)?)
    }

    fn held_lease_ids(&self) -> Result<Vec<LeaseId>, LeaseTrackingRepositoryError> {
        Ok(self.held()?)
    }

    fn pending_opening_balances(
        &self,
    ) -> Result<Vec<(LeaseId, Date, Money)>, LeaseTrackingRepositoryError> {
        Ok(self.pending()?)
    }
}
