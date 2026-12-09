import { useCallback, useEffect, useState, type FormEvent } from "react";
import {
  errorKind,
  errorMessage,
  type ErrorKind,
  type LeaseDisplayStatus,
  type LeaseRowDto,
  type LeaseTerms,
  type PropertyDto,
  type TenantDto,
} from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { formatAddress } from "./address";
import { tenantNames, unitName } from "./leaseDisplay";
import { formatMinor } from "./money";
import { SlideOver } from "./SlideOver";

interface LeasesScreenProps {
  call: Call;
  openRequest?: number;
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

const confirmationText = (leaseId: number) => `cancel lease ${leaseId}`;

const FILTERS = {
  All: () => true,
  Active: (status: LeaseDisplayStatus) => status === "Active",
  Signed: (status: LeaseDisplayStatus) => status === "Signed",
  Draft: (status: LeaseDisplayStatus) => status === "Draft",
  Ended: (status: LeaseDisplayStatus) => status === "Ended" || status === "Cancelled",
} satisfies Record<string, (status: LeaseDisplayStatus) => boolean>;

type Filter = keyof typeof FILTERS;

const FILTER_NAMES = Object.keys(FILTERS) as Filter[];

function unitPlace(properties: PropertyDto[], unitId: number) {
  for (const property of properties) {
    const unit = property.units.find((candidate) => candidate.id === unitId);
    if (unit) {
      return { label: unit.label, address: formatAddress(property.address) };
    }
  }
  return { label: `Unit ${unitId}`, address: null };
}

export function LeasesScreen({ call, openRequest = 0 }: LeasesScreenProps) {
  const [records, setRecords] = useState<Records | null>(null);
  const [filter, setFilter] = useState<Filter>("All");
  const [cancellingId, setCancellingId] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [drafting, setDrafting] = useState(false);
  const [draftRefusal, setDraftRefusal] = useState<string | null>(null);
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

  const openDraft = useCallback(() => {
    setDraftRefusal(null);
    setDrafting(true);
  }, []);

  useEffect(() => {
    if (openRequest > 0) openDraft();
  }, [openRequest, openDraft]);

  const closeDraft = () => {
    setDraftRefusal(null);
    setDrafting(false);
  };

  const draft = async (terms: LeaseTerms) => {
    setBusy(true);
    setDraftRefusal(null);
    try {
      await call("draft_lease", { terms });
    } catch (failure) {
      setDraftRefusal(refusalText(failure));
      setBusy(false);
      return;
    }
    setDrafting(false);
    setBusy(false);
    await reload().catch((failure) => setError(errorMessage(failure)));
  };

  const change = async (command: () => Promise<unknown>) => {
    setBusy(true);
    setError(null);
    try {
      await command();
      setCancellingId(null);
      await reload();
    } catch (failure) {
      setError(refusalText(failure));
    } finally {
      setBusy(false);
    }
  };

  const shown = records?.leases.filter((lease) => FILTERS[filter](lease.displayStatus)) ?? [];

  return (
    <section className="leases" aria-labelledby="leases-title">
      <h2 id="leases-title" className="leases-title">
        Leases
      </h2>
      {error && (
        <p className="leases-error" role="alert">
          {error}
        </p>
      )}
      {records === null ? (
        !error && <p>Loading…</p>
      ) : records.leases.length === 0 ? (
        <p>No leases yet.</p>
      ) : (
        <section className="card flush">
          <div className="lease-filters" role="group" aria-label="Filter leases">
            {FILTER_NAMES.map((name) => (
              <button
                key={name}
                type="button"
                className="lease-chip"
                aria-pressed={filter === name}
                onClick={() => setFilter(name)}
              >
                {name}
              </button>
            ))}
          </div>
          {shown.length === 0 ? (
            <p className="leases-none">No leases match this filter.</p>
          ) : (
            <table className="table" aria-label="Leases">
              <thead>
                <tr>
                  <th>Unit</th>
                  <th>Tenants</th>
                  <th>Term</th>
                  <th className="num">Rent</th>
                  <th>Status</th>
                  <th />
                </tr>
              </thead>
              <tbody>
                {shown.map((lease) => (
                  <LeaseRow
                    key={lease.id}
                    lease={lease}
                    records={records}
                    busy={busy}
                    cancelling={cancellingId === lease.id}
                    onSign={() => change(() => call("sign_lease", { leaseId: lease.id }))}
                    onStartCancel={() => setCancellingId(lease.id)}
                    onConfirmCancel={() => change(() => call("cancel_lease", { leaseId: lease.id }))}
                    onKeep={() => setCancellingId(null)}
                  />
                ))}
              </tbody>
            </table>
          )}
        </section>
      )}
      {drafting && records && (
        <SlideOver title="Draft lease" refusal={draftRefusal} onClose={closeDraft}>
          <DraftForm
            properties={records.properties}
            tenants={records.tenants}
            busy={busy}
            onInvalid={setDraftRefusal}
            onCancel={closeDraft}
            onSubmit={draft}
          />
        </SlideOver>
      )}
    </section>
  );
}

interface LeaseRowProps {
  lease: LeaseRowDto;
  records: Records;
  busy: boolean;
  cancelling: boolean;
  onSign: () => void;
  onStartCancel: () => void;
  onConfirmCancel: () => void;
  onKeep: () => void;
}

function LeaseRow({
  lease,
  records,
  busy,
  cancelling,
  onSign,
  onStartCancel,
  onConfirmCancel,
  onKeep,
}: LeaseRowProps) {
  const place = unitPlace(records.properties, lease.unitId);
  const status = lease.isHoldover ? "Holdover" : lease.displayStatus;
  return (
    <tr aria-label={`Lease ${lease.id}`}>
      <td className="strong">
        {place.label}
        {place.address && <small className="lease-address">{place.address}</small>}
      </td>
      <td>{tenantNames(records.tenants, lease.tenantIds)}</td>
      <td className="muted">
        {lease.start} – {lease.end}
      </td>
      <td className="num">{formatMinor(lease.currentRent, lease.currency)}</td>
      <td>
        <span className={`pill pill-${status.toLowerCase()}`}>{status}</span>
      </td>
      <td className="num">
        {lease.displayStatus === "Draft" && (
          <button
            type="button"
            className="btn-small"
            aria-label={`Sign lease ${lease.id}`}
            disabled={busy}
            onClick={onSign}
          >
            Sign
          </button>
        )}
        {lease.displayStatus === "Signed" &&
          (cancelling ? (
            <CancelConfirmation
              leaseId={lease.id}
              busy={busy}
              onConfirm={onConfirmCancel}
              onBack={onKeep}
            />
          ) : (
            <button
              type="button"
              className="btn-small ghost"
              aria-label={`Cancel lease ${lease.id}`}
              onClick={onStartCancel}
            >
              Cancel
            </button>
          ))}
      </td>
    </tr>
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
        <button type="submit" className="btn-small" disabled={busy || !confirmed}>
          Confirm cancellation
        </button>
        <button type="button" className="btn-small ghost" onClick={onBack} disabled={busy}>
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
  onSubmit: (terms: LeaseTerms) => Promise<void>;
  onCancel: () => void;
}

function DraftForm({ properties, tenants, busy, onInvalid, onSubmit, onCancel }: DraftFormProps) {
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

  const submit = (event: FormEvent) => {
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
    void onSubmit({
      unitId: Number(unitId),
      tenantIds,
      start,
      end,
      rent: rentMinor,
      dueDay: Number(dueDay),
      deposit: depositMinor,
    });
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
