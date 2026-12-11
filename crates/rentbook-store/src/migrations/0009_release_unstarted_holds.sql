-- Migration 7 held every lease that existed then, so each one would ask for a tracking start.
-- A lease that had not started yet has no earlier history to account for: billing for it
-- starts on its term start with no opening balance, as for any lease drafted without a
-- tracking start. Release those holds. "Today" is the device's local date when this runs.
DELETE FROM billing_lease_tracking
WHERE state = 'HELD'
  AND lease_id IN (
    SELECT id FROM leasing_lease WHERE term_start >= date('now', 'localtime')
  )
  AND lease_id NOT IN (SELECT lease_id FROM billing_entry);
