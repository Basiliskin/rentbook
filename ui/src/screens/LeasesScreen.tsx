import { useCallback, useEffect, useState, type FormEvent } from "react";
import {
  errorKind,
  errorMessage,
  type ErrorKind,
  type LeaseRowDto,
  type LeaseTerms,
  type PropertyDto,
  type TenantDto,
} from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { formatAddress } from "./address";

interface LeasesScreenProps {
  call: Call;
}

interface Records {
  leases: LeaseRowDto[];
  properties: PropertyDto[];
  tenants: TenantDto[];
}

const REFUSALS: Partial<Record<ErrorKind, string>> = {
  LeaseOverlap:
    "This unit already has a signed or active lease for some of these dates. Choose other dates, or cancel the other lease first.",
  UnknownUnit: "That unit is no longer on record. Choose another unit.",
  UnknownTenant: "One of the chosen tenants is no longer on record. Choose the tenants again.",
  InvalidDueDay: "The due day must be between 1 and 28.",
  InvalidTerm: "The lease must end after it starts.",
  NoTenants: "A lease needs at least one tenant.",
  InvalidTransition:
    "Only a draft lease can be signed, and only a signed lease that has not started yet can be cancelled.",
};

function refusalText(failure: unknown): string {
  return REFUSALS[errorKind(failure)] ?? errorMessage(failure);
}

/** Turns a typed amount such as "4500.50" into integer minor units, or null when it is not one. */
export function toMinorUnits(text: string): number | null {
  const match = /^(\d+)(?:\.(\d{1,2}))?$/.exec(text.trim());
  if (!match) {
    return null;
  }
  const minor = Number(match[1] + (match[2] ?? "").padEnd(2, "0"));
  return Number.isSafeInteger(minor) ? minor : null;
}

function formatMinor(minor: number, currency: string): string {
  const digits = String(minor < 0 ? -minor : minor).padStart(3, "0");
  const sign = minor < 0 ? "-" : "";
  return `${sign}${digits.slice(0, -2)}.${digits.slice(-2)} ${currency}`;
}

function unitName(properties: PropertyDto[], unitId: number): string {
  for (const property of properties) {
    const unit = property.units.find((candidate) => candidate.id === unitId);
    if (unit) {
      return `${formatAddress(property.address)} — ${unit.label}`;
    }
  }
  return `Unit ${unitId}`;
}

function tenantNames(tenants: TenantDto[], tenantIds: number[]): string {
  return tenantIds
    .map((id) => tenants.find((tenant) => tenant.id === id)?.displayName ?? `Tenant ${id}`)
    .join(", ");
}

const confirmationText = (leaseId: number) => `cancel lease ${leaseId}`;

export function LeasesScreen({ call }: LeasesScreenProps) {
  const [records, setRecords] = useState<Records | null>(null);
  const [cancellingId, setCancellingId] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const reload = useCallback(async () => {
    const [leases, properties, tenants] = await Promise.all([
      call("list_leases"),
      call("list_properties"),
      call("list_tenants"),
    ]);
    setRecords({ leases, properties, tenants });
  }, [call]);

  useEffect(() => {
    reload().catch((failure) => setError(errorMessage(failure)));
  }, [reload]);

  const save = async (change: () => Promise<unknown>) => {
    setBusy(true);
    setError(null);
    try {
      await change();
      setCancellingId(null);
      await reload();
      return true;
    } catch (failure) {
      setError(refusalText(failure));
      return false;
    } finally {
      setBusy(false);
    }
  };

  return (
    <section className="leases" aria-labelledby="leases-title">
      <h2 id="leases-title">Leases</h2>
      {error && (
        <p className="leases-error" role="alert">
          {error}
        </p>
      )}
      {records === null ? (
        !error && <p>Loading…</p>
      ) : (
        <>
          {records.leases.length === 0 && <p>No leases yet.</p>}
          <ul className="leases-list">
            {records.leases.map((lease) => (
              <li key={lease.id} className="lease">
                <div className="lease-header">
                  <span className="lease-unit">
                    Lease {lease.id}: {unitName(records.properties, lease.unitId)}
                  </span>
                  <span className={`lease-status lease-status-${lease.displayStatus.toLowerCase()}`}>
                    {lease.displayStatus}
                  </span>
                  {lease.isHoldover && <span className="lease-holdover">Holdover</span>}
                </div>
                <span>{tenantNames(records.tenants, lease.tenantIds)}</span>
                <span className="lease-terms">
                  {lease.start} to {lease.end} · rent {formatMinor(lease.currentRent, lease.currency)}{" "}
                  due on day {lease.dueDay} · deposit {formatMinor(lease.deposit, lease.currency)}
                </span>
                {lease.displayStatus === "Draft" && (
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => save(() => call("sign_lease", { leaseId: lease.id }))}
                  >
                    Sign lease {lease.id}
                  </button>
                )}
                {lease.displayStatus === "Signed" &&
                  (cancellingId === lease.id ? (
                    <CancelConfirmation
                      leaseId={lease.id}
                      busy={busy}
                      onConfirm={() => save(() => call("cancel_lease", { leaseId: lease.id }))}
                      onBack={() => setCancellingId(null)}
                    />
                  ) : (
                    <button type="button" onClick={() => setCancellingId(lease.id)}>
                      Cancel lease {lease.id}
                    </button>
                  ))}
              </li>
            ))}
          </ul>
          <DraftForm
            properties={records.properties}
            tenants={records.tenants}
            busy={busy}
            onInvalid={setError}
            onSubmit={(terms) => save(() => call("draft_lease", { terms }))}
          />
        </>
      )}
    </section>
  );
}

interface CancelConfirmationProps {
  leaseId: number;
  busy: boolean;
  onConfirm: () => void;
  onBack: () => void;
}

function CancelConfirmation({ leaseId, busy, onConfirm, onBack }: CancelConfirmationProps) {
  const [typed, setTyped] = useState("");
  const expected = confirmationText(leaseId);
  const confirmed = typed === expected;

  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (confirmed) {
      onConfirm();
    }
  };

  return (
    <form className="lease-cancel" aria-label={`Cancel lease ${leaseId}`} onSubmit={submit}>
      <label>
        Type <strong>{expected}</strong> to cancel this lease
        <input autoComplete="off" value={typed} onChange={(event) => setTyped(event.target.value)} />
      </label>
      <div className="leases-form-actions">
        <button type="submit" disabled={busy || !confirmed}>
          Confirm cancellation
        </button>
        <button type="button" onClick={onBack} disabled={busy}>
          Keep lease
        </button>
      </div>
    </form>
  );
}

interface DraftFormProps {
  properties: PropertyDto[];
  tenants: TenantDto[];
  busy: boolean;
  onInvalid: (message: string) => void;
  onSubmit: (terms: LeaseTerms) => Promise<boolean>;
}

function DraftForm({ properties, tenants, busy, onInvalid, onSubmit }: DraftFormProps) {
  const [unitId, setUnitId] = useState("");
  const [tenantIds, setTenantIds] = useState<number[]>([]);
  const [start, setStart] = useState("");
  const [end, setEnd] = useState("");
  const [rent, setRent] = useState("");
  const [dueDay, setDueDay] = useState("1");
  const [deposit, setDeposit] = useState("0");

  const toggleTenant = (tenantId: number) =>
    setTenantIds((chosen) =>
      chosen.includes(tenantId) ? chosen.filter((id) => id !== tenantId) : [...chosen, tenantId],
    );

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    const rentMinor = toMinorUnits(rent);
    const depositMinor = toMinorUnits(deposit);
    if (unitId === "" || tenantIds.length === 0) {
      onInvalid("Choose a unit and at least one tenant.");
      return;
    }
    if (rentMinor === null || depositMinor === null) {
      onInvalid("Enter rent and deposit as plain amounts such as 4500 or 4500.50.");
      return;
    }
    const saved = await onSubmit({
      unitId: Number(unitId),
      tenantIds,
      start,
      end,
      rent: rentMinor,
      dueDay: Number(dueDay),
      deposit: depositMinor,
    });
    if (saved) {
      setUnitId("");
      setTenantIds([]);
      setStart("");
      setEnd("");
      setRent("");
      setDueDay("1");
      setDeposit("0");
    }
  };

  return (
    <form className="leases-form" aria-label="Draft lease" onSubmit={submit}>
      <label>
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
      <fieldset className="leases-tenants">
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
        Start date
        <input type="date" value={start} onChange={(event) => setStart(event.target.value)} />
      </label>
      <label>
        End date
        <input type="date" value={end} onChange={(event) => setEnd(event.target.value)} />
      </label>
      <label>
        Monthly rent
        <input inputMode="decimal" value={rent} onChange={(event) => setRent(event.target.value)} />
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
      <label>
        Deposit
        <input
          inputMode="decimal"
          value={deposit}
          onChange={(event) => setDeposit(event.target.value)}
        />
      </label>
      <div className="leases-form-actions">
        <button type="submit" disabled={busy}>
          Draft lease
        </button>
      </div>
    </form>
  );
}
