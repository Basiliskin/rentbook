# Leases never end automatically

A lease stays Active after its end date (a Holdover) and keeps billing monthly at its last rent until the landlord explicitly ends or renews it. We chose this over ending leases on their end date because tenants often stay on without a signed renewal, and auto-ending would silently stop billing: a forgotten renewal would look like free rent. Nagging on the dashboard is cheaper than lost income.

## Consequences

- RentPoster bills Active leases through today, not through the end date.
- An Active lease past its end date still blocks other leases on that unit until it is ended.
- Do not add a scheduled "expire leases" job; the Holdovers list on the dashboard is the intended prompt.
