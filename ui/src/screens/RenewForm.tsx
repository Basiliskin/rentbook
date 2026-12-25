import { useState, type FormEvent } from "react";
import { errorKind, errorMessage, type ErrorKind, type LeaseRowDto, type LeaseTerms, type TenantDto } from "../ipc/contract";
import { minorToInput, toMinorUnits } from "./money";
import { NOTICE_DAYS_HINT, noticeDaysInput, parseNoticeDays } from "./SetNoticePeriodForm";

const REFUSALS: Partial<Record<ErrorKind, string>> = {
  InvalidTransition: "Only an active lease can be renewed. This lease may have changed; reload the page.",
  RenewalOnDifferentUnit: "A renewal must be for the same unit as the lease it renews.",
  RenewalAlreadyPending: "This lease already has a renewal waiting to start.",
  RenewalStartsInPast: "A renewal cannot start before today. Choose a later start date.",
  UnknownUnit: "That unit is no longer on record.",
  UnknownTenant: "One of the chosen tenants is no longer on record. Choose the tenants again.",
  InvalidTerm: "The renewal must end after it starts.",
  NoTenants: "A renewal needs at least one tenant.",
  InvalidDueDay: "The due day must be between 1 and 28.",
};

export function renewLeaseRefusal(failure: unknown): string {
  return REFUSALS[errorKind(failure)] ?? errorMessage(failure);
}

interface RenewFormProps {
  lease: LeaseRowDto;
  unit: string;
  tenants: TenantDto[];
  busy: boolean;
  onInvalid: (message: string) => void;
  onSubmit: (terms: LeaseTerms) => void;
  onCancel: () => void;
}

export function RenewForm({ lease, unit, tenants, busy, onInvalid, onSubmit, onCancel }: RenewFormProps) {
  const [tenantIds, setTenantIds] = useState<number[]>(lease.tenantIds);
  const [start, setStart] = useState(lease.renewalStart ?? "");
  const [end, setEnd] = useState(lease.renewalEnd ?? "");
  const [rent, setRent] = useState(minorToInput(lease.currentRent));
  const [dueDay, setDueDay] = useState(String(lease.dueDay));
  const [deposit, setDeposit] = useState(minorToInput(lease.deposit));
  const [notice, setNotice] = useState(noticeDaysInput(lease.noticeDays));

  const toggleTenant = (tenantId: number) =>
    setTenantIds((chosen) =>
      chosen.includes(tenantId) ? chosen.filter((id) => id !== tenantId) : [...chosen, tenantId],
    );

  const submit = (event: FormEvent) => {
    event.preventDefault();
    const rentMinor = toMinorUnits(rent);
    const depositMinor = toMinorUnits(deposit);
    const noticeDays = parseNoticeDays(notice);
    if (tenantIds.length === 0) {
      onInvalid("Choose at least one tenant.");
      return;
    }
    if (start === "" || end === "") {
      onInvalid("Choose the start and end dates of the renewal.");
      return;
    }
    if (rentMinor === null || depositMinor === null) {
      onInvalid("Enter rent and deposit as plain amounts such as 4500 or 4500.50.");
      return;
    }
    if (noticeDays === undefined) {
      onInvalid(NOTICE_DAYS_HINT);
      return;
    }
    const terms: LeaseTerms = {
      unitId: lease.unitId,
      tenantIds,
      start,
      end,
      rent: rentMinor,
      dueDay: Number(dueDay),
      deposit: depositMinor,
    };
    if (noticeDays !== null) terms.noticeDays = noticeDays;
    onSubmit(terms);
  };

  return (
    <form className="slide-over-form" aria-label="Renew lease" onSubmit={submit}>
      <dl className="lease-summary span2">
        <dt>Unit</dt>
        <dd>{unit}</dd>
        <dt>Current term</dt>
        <dd>
          {lease.start} – {lease.end}
        </dd>
      </dl>
      <fieldset className="leases-tenants span2">
        <legend>Tenants</legend>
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
        Monthly rent ({lease.currency})
        <input inputMode="decimal" value={rent} onChange={(event) => setRent(event.target.value)} />
      </label>
      <label>
        Deposit ({lease.currency})
        <input inputMode="decimal" value={deposit} onChange={(event) => setDeposit(event.target.value)} />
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
        <input type="number" min={1} max={28} value={dueDay} onChange={(event) => setDueDay(event.target.value)} />
      </label>
      <label>
        Notice period (days)
        <input inputMode="numeric" value={notice} onChange={(event) => setNotice(event.target.value)} />
      </label>
      <div className="leases-form-actions span2">
        <button type="submit" className="btn-primary" disabled={busy}>
          Save renewal
        </button>
        <button type="button" className="btn-secondary" onClick={onCancel} disabled={busy}>
          Cancel
        </button>
      </div>
    </form>
  );
}
