import { useState, type FormEvent } from "react";
import type { DraftLeaseTerms, PropertyDto, TenantDto } from "../ipc/contract";
import { unitName } from "./leaseDisplay";
import { toMinorUnits } from "./money";
import { NO_TRACKING_START, OPENING_BALANCE_HINT, openingBalanceMinor, TrackingStartFields } from "./TrackingStartForm";

interface DraftLeaseFormProps {
  properties: PropertyDto[];
  tenants: TenantDto[];
  busy: boolean;
  onInvalid: (message: string) => void;
  onSubmit: (terms: DraftLeaseTerms) => void;
  onCancel: () => void;
}

export function DraftLeaseForm({ properties, tenants, busy, onInvalid, onSubmit, onCancel }: DraftLeaseFormProps) {
  const [unitId, setUnitId] = useState("");
  const [tenantIds, setTenantIds] = useState<number[]>([]);
  const [start, setStart] = useState("");
  const [end, setEnd] = useState("");
  const [rent, setRent] = useState("");
  const [dueDay, setDueDay] = useState("1");
  const [deposit, setDeposit] = useState("0");
  const [tracking, setTracking] = useState(NO_TRACKING_START);

  const toggleTenant = (tenantId: number) =>
    setTenantIds((chosen) =>
      chosen.includes(tenantId) ? chosen.filter((id) => id !== tenantId) : [...chosen, tenantId],
    );

  const submit = (event: FormEvent) => {
    event.preventDefault();
    const rentMinor = toMinorUnits(rent);
    const depositMinor = toMinorUnits(deposit);
    const openingBalance = openingBalanceMinor(tracking);
    if (unitId === "" || tenantIds.length === 0) {
      onInvalid("Choose a unit and at least one tenant.");
      return;
    }
    if (rentMinor === null || depositMinor === null) {
      onInvalid("Enter rent and deposit as plain amounts such as 4500 or 4500.50.");
      return;
    }
    if (openingBalance === null) {
      onInvalid(OPENING_BALANCE_HINT);
      return;
    }
    if (openingBalance !== undefined && tracking.trackingStart === "") {
      onInvalid("Choose the tracking start the opening balance is carried in on.");
      return;
    }
    const terms: DraftLeaseTerms = {
      unitId: Number(unitId),
      tenantIds,
      start,
      end,
      rent: rentMinor,
      dueDay: Number(dueDay),
      deposit: depositMinor,
    };
    if (tracking.trackingStart !== "") terms.trackingStart = tracking.trackingStart;
    if (openingBalance !== undefined) terms.openingBalance = openingBalance;
    onSubmit(terms);
  };

  return (
    <form className="slide-over-form" aria-label="Draft lease" onSubmit={submit}>
      <label className="span2">
        Unit
        <select value={unitId} onChange={(event) => setUnitId(event.target.value)}>
          <option value="">Choose a unit</option>
          {properties.flatMap((property) =>
            property.units.map((unit) => (
              <option key={unit.id} value={unit.id}>
                {unitName(properties, unit.id)}
              </option>
            )),
          )}
        </select>
      </label>
      <fieldset className="leases-tenants span2">
        <legend>Tenants</legend>
        {tenants.length === 0 && <p>Add a tenant first.</p>}
        {tenants.map((tenant) => (
          <label key={tenant.id}>
            <input
              type="checkbox"
              checked={tenantIds.includes(tenant.id)}
              onChange={() => toggleTenant(tenant.id)}
            />
            {tenant.displayName}
          </label>
        ))}
      </fieldset>
      <label>
        Monthly rent
        <input inputMode="decimal" value={rent} onChange={(event) => setRent(event.target.value)} />
      </label>
      <label>
        Deposit
        <input
          inputMode="decimal"
          value={deposit}
          onChange={(event) => setDeposit(event.target.value)}
        />
      </label>
      <label>
        Start date
        <input type="date" value={start} onChange={(event) => setStart(event.target.value)} />
      </label>
      <label>
        End date
        <input type="date" value={end} onChange={(event) => setEnd(event.target.value)} />
      </label>
      <label>
        Due day of the month
        <input
          type="number"
          min={1}
          max={28}
          value={dueDay}
          onChange={(event) => setDueDay(event.target.value)}
        />
      </label>
      <TrackingStartFields
        legend="Already running before Rentbook? (optional)"
        values={tracking}
        onChange={setTracking}
      />
      <div className="leases-form-actions span2">
        <button type="submit" className="btn-primary" disabled={busy}>
          Save draft
        </button>
        <button type="button" className="btn-secondary" onClick={onCancel} disabled={busy}>
          Cancel
        </button>
      </div>
    </form>
  );
}
