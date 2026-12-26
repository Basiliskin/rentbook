//! Deleting a Document can take away a Deduction's evidence, so it touches Documents and Billing
//! and lives here, beside expense and vendor removal.

use std::collections::BTreeSet;

use crate::billing::domain::DepositError;
use crate::documents::application::{bulk_delete_documents, delete_document, DocumentRepository};
use crate::documents::domain::BlobAddress;
use crate::shared::DocumentId;

use super::{AppError, UnitOfWorkTransaction};

/// Deletes one Document and drops it as evidence, in the caller's run (INV-B28). Returns the
/// address of its file when no other Document uses it.
pub fn delete_stored_document(
    tx: &mut dyn UnitOfWorkTransaction,
    id: DocumentId,
) -> Result<Option<BlobAddress>, AppError> {
    delete_keeping_evidence(tx, &[id], |documents| delete_document(documents, id))
}

/// Deletes each listed Document once and drops them as evidence, in the caller's run (INV-B28).
/// A refusal leaves the earlier deletes to that run to roll back.
pub fn delete_stored_documents(
    tx: &mut dyn UnitOfWorkTransaction,
    ids: &[DocumentId],
) -> Result<Vec<BlobAddress>, AppError> {
    delete_keeping_evidence(tx, ids, |documents| bulk_delete_documents(documents, ids))
}

/// INV-B28: every Deduction not undone keeps at least one evidence Document. It is checked on
/// what remains after the whole request, since two Documents proving one Deduction can go
/// together.
fn delete_keeping_evidence<T>(
    tx: &mut dyn UnitOfWorkTransaction,
    ids: &[DocumentId],
    delete: impl FnOnce(&mut dyn DocumentRepository) -> Result<T, AppError>,
) -> Result<T, AppError> {
    let released = delete(tx.documents().0)?;
    let deposits = tx.deposits().0;
    let mut proved = BTreeSet::new();
    for &id in ids {
        proved.extend(deposits.deductions_proved_by(id)?);
        deposits.remove_evidence(id)?;
    }
    for (lease_id, deduction) in proved {
        let undone = deposits
            .get(lease_id)?
            .is_some_and(|account| account.is_reversed(deduction));
        if !undone && deposits.evidence_of(lease_id, deduction)?.is_empty() {
            return Err(DepositError::LastEvidence.into());
        }
    }
    Ok(released)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::billing::application::settled_lease::{document, SettledLease, TODAY};
    use crate::billing::application::NewDeductionKind::{Cleaning, Damage};

    fn delete(world: &mut SettledLease, raw: u64) -> Result<(), AppError> {
        world.change(|tx| delete_stored_document(tx, document(raw)).map(|_| ()))
    }

    fn delete_all(world: &mut SettledLease, raws: &[u64]) -> Result<(), AppError> {
        let ids: Vec<DocumentId> = raws.iter().copied().map(document).collect();
        world.change(|tx| delete_stored_documents(tx, &ids).map(|_| ()))
    }

    fn last_evidence() -> Result<(), AppError> {
        Err(DepositError::LastEvidence.into())
    }

    fn proved_by(evidence: &[u64]) -> SettledLease {
        let mut world = SettledLease::ended();
        world.deduct(Damage, 1_000, TODAY, evidence).unwrap();
        world
    }

    #[test]
    fn inv_b28_either_of_two_evidence_documents_can_go_but_not_the_one_left() {
        for (first, left) in [(1, 2), (2, 1)] {
            let mut world = proved_by(&[1, 2]);

            assert_eq!(delete(&mut world, first), Ok(()));
            assert_eq!(world.live_evidence(), [document(left)]);
            let before = world.stored();
            assert_eq!(delete(&mut world, left), last_evidence());
            assert_eq!(world.stored(), before);
        }
    }

    #[test]
    fn inv_b28_two_evidence_documents_of_one_deduction_cannot_go_together() {
        let mut world = proved_by(&[1, 2]);
        let before = world.stored();

        assert_eq!(delete_all(&mut world, &[1, 2]), last_evidence());
        assert_eq!(delete_all(&mut world, &[2, 1, 2]), last_evidence());

        assert_eq!(world.stored(), before);
        assert_eq!(before.documents, [document(1), document(2), document(3)]);
    }

    #[test]
    fn inv_b28_an_unrelated_document_stays_when_the_last_evidence_is_in_the_same_request() {
        let mut world = proved_by(&[1]);
        let before = world.stored();

        assert_eq!(delete_all(&mut world, &[3, 1]), last_evidence());
        assert_eq!(world.stored(), before);

        assert_eq!(delete_all(&mut world, &[2, 3]), Ok(()));
        assert_eq!(world.stored().documents, [document(1)]);
    }

    #[test]
    fn inv_b28_a_document_proving_two_deductions_goes_only_after_both_are_undone() {
        let mut world = proved_by(&[1]);
        world.deduct(Cleaning, 1_000, TODAY, &[1]).unwrap();

        assert_eq!(delete(&mut world, 1), last_evidence());
        world.undo(2).unwrap();
        assert_eq!(delete(&mut world, 1), last_evidence());
        assert_eq!(world.live_evidence(), [document(1)]);
        world.undo(3).unwrap();
        assert_eq!(delete(&mut world, 1), Ok(()));

        let stored = world.stored();
        assert_eq!(stored.documents, [document(2), document(3)]);
        assert!(stored.evidence.iter().all(|(_, proof)| proof.is_empty()));
    }

    #[test]
    fn deleting_a_document_not_on_record_changes_nothing() {
        let mut world = proved_by(&[1]);
        let before = world.stored();
        let missing = Err(AppError::DocumentNotFound(document(42)));

        assert_eq!(delete(&mut world, 42), missing);
        assert_eq!(delete_all(&mut world, &[3, 42]), missing);
        assert_eq!(world.stored(), before);
    }
}
