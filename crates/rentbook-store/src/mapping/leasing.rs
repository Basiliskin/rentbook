use rentbook_core::leasing::domain::{EndReason, LeaseStatus};

use super::MappingError;

pub(crate) fn status_text(status: LeaseStatus) -> &'static str {
    match status {
        LeaseStatus::Draft => "DRAFT",
        LeaseStatus::Signed => "SIGNED",
        LeaseStatus::Active => "ACTIVE",
        LeaseStatus::Ended => "ENDED",
    }
}

pub(crate) fn status_from_text(text: &str) -> Result<LeaseStatus, MappingError> {
    match text {
        "DRAFT" => Ok(LeaseStatus::Draft),
        "SIGNED" => Ok(LeaseStatus::Signed),
        "ACTIVE" => Ok(LeaseStatus::Active),
        "ENDED" => Ok(LeaseStatus::Ended),
        other => Err(MappingError::UnknownStatus(other.to_owned())),
    }
}

pub(crate) fn end_reason_text(reason: EndReason) -> &'static str {
    match reason {
        EndReason::MovedOut => "MOVED_OUT",
        EndReason::Terminated => "TERMINATED",
        EndReason::Renewed => "RENEWED",
        EndReason::Cancelled => "CANCELLED",
    }
}

pub(crate) fn end_reason_from_text(text: &str) -> Result<EndReason, MappingError> {
    match text {
        "MOVED_OUT" => Ok(EndReason::MovedOut),
        "TERMINATED" => Ok(EndReason::Terminated),
        "RENEWED" => Ok(EndReason::Renewed),
        "CANCELLED" => Ok(EndReason::Cancelled),
        other => Err(MappingError::UnknownEndReason(other.to_owned())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_status_has_fixed_text_that_reads_back() {
        for (status, text) in [
            (LeaseStatus::Draft, "DRAFT"),
            (LeaseStatus::Signed, "SIGNED"),
            (LeaseStatus::Active, "ACTIVE"),
            (LeaseStatus::Ended, "ENDED"),
        ] {
            assert_eq!(status_text(status), text);
            assert_eq!(status_from_text(text).unwrap(), status);
        }
    }

    #[test]
    fn every_end_reason_has_fixed_text_that_reads_back() {
        for (reason, text) in [
            (EndReason::MovedOut, "MOVED_OUT"),
            (EndReason::Terminated, "TERMINATED"),
            (EndReason::Renewed, "RENEWED"),
            (EndReason::Cancelled, "CANCELLED"),
        ] {
            assert_eq!(end_reason_text(reason), text);
            assert_eq!(end_reason_from_text(text).unwrap(), reason);
        }
    }

    #[test]
    fn unknown_or_differently_cased_text_is_rejected() {
        for bad in ["PAUSED", "Active", "active", ""] {
            assert!(status_from_text(bad).is_err(), "{bad:?} accepted");
        }
        for bad in ["EVICTED", "MovedOut", ""] {
            assert!(end_reason_from_text(bad).is_err(), "{bad:?} accepted");
        }
    }
}
