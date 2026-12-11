import { useCallback, useEffect, useState, type FormEvent } from "react";
import {
  errorKind,
  errorMessage,
  type ErrorKind,
  type LeaseDisplayStatus,
  type LeaseRowDto,
  type PropertyDto,
  type TenantDto,
} from "../ipc/contract";
import type { Call, RawCall } from "../ipc/invoke";
import { formatAddress } from "./address";
import { ChangeRentForm, changeRentRefusal } from "./ChangeRentForm";
import { DocumentsPanel } from "./DocumentsPanel";
import { DraftLeaseForm } from "./DraftLeaseForm";
import { EndLeaseForm, endLeaseRefusal } from "./EndLeaseForm";
import { tenantNames, unitName } from "./leaseDisplay";
import { LedgerPanel } from "./LedgerPanel";
import { formatMinor } from "./money";
import { PostRentButton } from "./PostRentButton";
import { RecordPaymentForm, recordPaymentRefusal } from "./RecordPaymentForm";
import { RenewForm, renewLeaseRefusal } from "./RenewForm";
import { SlideOver } from "./SlideOver";
import { TrackingStartForm, trackingStartRefusal } from "./TrackingStartForm";

interface LeasesScreenProps {
  call: Call;
  callRaw: RawCall;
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

function discardRefusal(failure: unknown): string {
  return errorKind(failure) === "InvalidTransition" ? "Only a draft lease can be discarded." : errorMessage(failure);
}

type Panel =
  | { kind: "draft" }
  | { kind: "end"; lease: LeaseRowDto }
  | { kind: "changeRent"; lease: LeaseRowDto }
  | { kind: "renew"; lease: LeaseRowDto }
  | { kind: "recordPayment"; lease: LeaseRowDto }
  | { kind: "setTrackingStart"; lease: LeaseRowDto }
  | { kind: "ledger"; lease: LeaseRowDto }
  | { kind: "documents"; lease: LeaseRowDto };

const RENT_CHANGEABLE: ReadonlySet<LeaseDisplayStatus> = new Set(["Draft", "Signed", "Active"]);

const canRecordPayment = (lease: LeaseRowDto) =>
  (lease.displayStatus === "Active" || lease.displayStatus === "Ended") && !lease.needsTrackingStart;

interface ConfirmationWording {
  phrase: string;
  formName: string;
  purpose: string;
  submitLabel: string;
  backLabel: string;
}

const cancelWording = (leaseId: number): ConfirmationWording => ({
  phrase: `cancel lease ${leaseId}`,
  formName: `Cancel lease ${leaseId}`,
  purpose: "to cancel this lease",
  submitLabel: "Confirm cancellation",
  backLabel: "Keep lease",
});

const discardWording = (leaseId: number): ConfirmationWording => ({
  phrase: `discard lease ${leaseId}`,
  formName: `Discard lease ${leaseId}`,
  purpose: "to discard this draft",
  submitLabel: "Confirm discard",
  backLabel: "Keep draft",
});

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

export function LeasesScreen({ call, callRaw, openRequest = 0 }: LeasesScreenProps) {
  const [records, setRecords] = useState<Records | null>(null);
  const [filter, setFilter] = useState<Filter>("All");
  const [cancellingId, setCancellingId] = useState<number | null>(null);
  const [discardingId, setDiscardingId] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [panel, setPanel] = useState<Panel | null>(null);
  const [panelRefusal, setPanelRefusal] = useState<string | null>(null);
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

  const openPanel = useCallback((next: Panel) => {
    setPanelRefusal(null);
    setPanel(next);
  }, []);

  useEffect(() => {
    if (openRequest > 0) openPanel({ kind: "draft" });
  }, [openRequest, openPanel]);

  const closePanel = () => {
    setPanelRefusal(null);
    setPanel(null);
  };

  const submitPanel = async (command: () => Promise<unknown>, explain: (failure: unknown) => string) => {
    setBusy(true);
    setPanelRefusal(null);
    try {
      await command();
    } catch (failure) {
      setPanelRefusal(explain(failure));
      setBusy(false);
      return;
    }
    setPanel(null);
    setBusy(false);
    await reload().catch((failure) => setError(errorMessage(failure)));
  };

  const change = async (command: () => Promise<unknown>, explain = refusalText) => {
    setBusy(true);
    setError(null);
    try {
      await command();
      setCancellingId(null);
      setDiscardingId(null);
      await reload();
    } catch (failure) {
      setError(explain(failure));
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
      <PostRentButton call={call} />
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
                    discarding={discardingId === lease.id}
                    onSign={() => change(() => call("sign_lease", { leaseId: lease.id }))}
                    onStartCancel={() => setCancellingId(lease.id)}
                    onConfirmCancel={() => change(() => call("cancel_lease", { leaseId: lease.id }))}
                    onKeep={() => setCancellingId(null)}
                    onStartDiscard={() => setDiscardingId(lease.id)}
                    onConfirmDiscard={() =>
                      change(() => call("discard_lease", { leaseId: lease.id }), discardRefusal)
                    }
                    onKeepDraft={() => setDiscardingId(null)}
                    onEnd={() => openPanel({ kind: "end", lease })}
                    onChangeRent={() => openPanel({ kind: "changeRent", lease })}
                    onRenew={() => openPanel({ kind: "renew", lease })}
                    onSetTrackingStart={() => openPanel({ kind: "setTrackingStart", lease })}
                    onRecordPayment={() => openPanel({ kind: "recordPayment", lease })}
                    onLedger={() => openPanel({ kind: "ledger", lease })}
                    onDocuments={() => openPanel({ kind: "documents", lease })}
                  />
                ))}
              </tbody>
            </table>
          )}
        </section>
      )}
      {panel?.kind === "draft" && records && (
        <SlideOver title="Draft lease" refusal={panelRefusal} onClose={closePanel}>
          <DraftLeaseForm
            properties={records.properties}
            tenants={records.tenants}
            busy={busy}
            onInvalid={setPanelRefusal}
            onCancel={closePanel}
            onSubmit={(terms) =>
              submitPanel(
                () => call("draft_lease", { terms }),
                (failure) => trackingStartRefusal(failure, refusalText),
              )
            }
          />
        </SlideOver>
      )}
      {panel?.kind === "end" && records && (
        <SlideOver title="End lease" refusal={panelRefusal} onClose={closePanel}>
          <EndLeaseForm
            unit={unitName(records.properties, panel.lease.unitId)}
            tenants={tenantNames(records.tenants, panel.lease.tenantIds)}
            busy={busy}
            onInvalid={setPanelRefusal}
            onCancel={closePanel}
            onSubmit={(actualEnd) =>
              submitPanel(() => call("end_lease", { leaseId: panel.lease.id, actualEnd }), endLeaseRefusal)
            }
          />
        </SlideOver>
      )}
      {panel?.kind === "changeRent" && records && (
        <SlideOver title="Change rent" refusal={panelRefusal} onClose={closePanel}>
          <ChangeRentForm
            unit={unitName(records.properties, panel.lease.unitId)}
            tenants={tenantNames(records.tenants, panel.lease.tenantIds)}
            currentRent={panel.lease.currentRent}
            currency={panel.lease.currency}
            busy={busy}
            onInvalid={setPanelRefusal}
            onCancel={closePanel}
            onSubmit={({ effectiveFrom, amountMinor }) =>
              submitPanel(
                () => call("change_rent", { leaseId: panel.lease.id, effectiveFrom, amountMinor }),
                changeRentRefusal,
              )
            }
          />
        </SlideOver>
      )}
      {panel?.kind === "renew" && records && (
        <SlideOver title="Renew lease" refusal={panelRefusal} onClose={closePanel}>
          <RenewForm
            lease={panel.lease}
            unit={unitName(records.properties, panel.lease.unitId)}
            tenants={records.tenants}
            busy={busy}
            onInvalid={setPanelRefusal}
            onCancel={closePanel}
            onSubmit={(terms) =>
              submitPanel(() => call("draft_renewal", { priorLeaseId: panel.lease.id, terms }), renewLeaseRefusal)
            }
          />
        </SlideOver>
      )}
      {panel?.kind === "recordPayment" && records && (
        <SlideOver title="Record payment" refusal={panelRefusal} onClose={closePanel}>
          <RecordPaymentForm
            call={call}
            leaseId={panel.lease.id}
            currency={panel.lease.currency}
            unit={unitName(records.properties, panel.lease.unitId)}
            tenants={tenantNames(records.tenants, panel.lease.tenantIds)}
            busy={busy}
            onRefusal={setPanelRefusal}
            onCancel={closePanel}
            onSubmit={(payment) =>
              submitPanel(() => call("record_payment", { leaseId: panel.lease.id, ...payment }), recordPaymentRefusal)
            }
          />
        </SlideOver>
      )}
      {panel?.kind === "setTrackingStart" && records && (
        <SlideOver title="Set tracking start" refusal={panelRefusal} onClose={closePanel}>
          <TrackingStartForm
            unit={unitName(records.properties, panel.lease.unitId)}
            tenants={tenantNames(records.tenants, panel.lease.tenantIds)}
            leaseStart={panel.lease.start}
            busy={busy}
            onInvalid={setPanelRefusal}
            onCancel={closePanel}
            onSubmit={(tracking) =>
              submitPanel(
                () => call("set_tracking_start", { leaseId: panel.lease.id, ...tracking }),
                trackingStartRefusal,
              )
            }
          />
        </SlideOver>
      )}
      {panel?.kind === "ledger" && (
        <SlideOver title="Ledger" refusal={panelRefusal} onClose={closePanel}>
          <LedgerPanel
            call={call}
            leaseId={panel.lease.id}
            currency={panel.lease.currency}
            onRefusal={setPanelRefusal}
          />
        </SlideOver>
      )}
      {panel?.kind === "documents" && (
        <SlideOver title="Documents" refusal={panelRefusal} onClose={closePanel}>
          <DocumentsPanel
            call={call}
            callRaw={callRaw}
            entityKind="lease"
            entityId={panel.lease.id}
            onRefusal={setPanelRefusal}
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
  discarding: boolean;
  onSign: () => void;
  onStartCancel: () => void;
  onConfirmCancel: () => void;
  onKeep: () => void;
  onStartDiscard: () => void;
  onConfirmDiscard: () => void;
  onKeepDraft: () => void;
  onEnd: () => void;
  onChangeRent: () => void;
  onRenew: () => void;
  onSetTrackingStart: () => void;
  onRecordPayment: () => void;
  onLedger: () => void;
  onDocuments: () => void;
}

function LeaseRow({
  lease,
  records,
  busy,
  cancelling,
  discarding,
  onSign,
  onStartCancel,
  onConfirmCancel,
  onKeep,
  onStartDiscard,
  onConfirmDiscard,
  onKeepDraft,
  onEnd,
  onChangeRent,
  onRenew,
  onSetTrackingStart,
  onRecordPayment,
  onLedger,
  onDocuments,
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
        {lease.needsTrackingStart && <span className="pill pill-needs-tracking">Needs tracking start</span>}
      </td>
      <td className="num">
        {discarding && lease.displayStatus === "Draft" ? (
          <TypedConfirmation
            wording={discardWording(lease.id)}
            busy={busy}
            onConfirm={onConfirmDiscard}
            onBack={onKeepDraft}
          />
        ) : (
          <>
            {lease.needsTrackingStart && (
              <button
                type="button"
                className="btn-small"
                aria-label={`Set tracking start for lease ${lease.id}`}
                disabled={busy}
                onClick={onSetTrackingStart}
              >
                Set tracking start
              </button>
            )}
            {lease.displayStatus === "Draft" && (
              <>
                <button
                  type="button"
                  className="btn-small"
                  aria-label={`Sign lease ${lease.id}`}
                  disabled={busy}
                  onClick={onSign}
                >
                  Sign
                </button>
                <button
                  type="button"
                  className="btn-small ghost"
                  aria-label={`Discard lease ${lease.id}`}
                  disabled={busy}
                  onClick={onStartDiscard}
                >
                  Discard
                </button>
              </>
            )}
            {lease.displayStatus === "Signed" &&
              (cancelling ? (
                <TypedConfirmation
                  wording={cancelWording(lease.id)}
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
            {lease.displayStatus === "Active" && (
              <>
                {lease.hasPendingRenewal ? (
                  <span className="lease-note">Renewal pending</span>
                ) : (
                  <button
                    type="button"
                    className="btn-small ghost"
                    aria-label={`Renew lease ${lease.id}`}
                    disabled={busy}
                    onClick={onRenew}
                  >
                    Renew
                  </button>
                )}
                <button
                  type="button"
                  className="btn-small ghost"
                  aria-label={`End lease ${lease.id}`}
                  disabled={busy}
                  onClick={onEnd}
                >
                  End
                </button>
              </>
            )}
            {canRecordPayment(lease) && (
              <button
                type="button"
                className="btn-small"
                aria-label={`Record payment for lease ${lease.id}`}
                disabled={busy}
                onClick={onRecordPayment}
              >
                Record payment
              </button>
            )}
            {RENT_CHANGEABLE.has(lease.displayStatus) && (
              <button
                type="button"
                className="btn-small ghost"
                aria-label={`Change rent for lease ${lease.id}`}
                disabled={busy}
                onClick={onChangeRent}
              >
                Change rent
              </button>
            )}
            <button
              type="button"
              className="btn-small ghost"
              aria-label={`Ledger for lease ${lease.id}`}
              onClick={onLedger}
            >
              Ledger
            </button>
            <button
              type="button"
              className="btn-small ghost"
              aria-label={`Documents for lease ${lease.id}`}
              onClick={onDocuments}
            >
              Documents
            </button>
          </>
        )}
      </td>
    </tr>
  );
}

interface TypedConfirmationProps {
  wording: ConfirmationWording;
  busy: boolean;
  onConfirm: () => void;
  onBack: () => void;
}

function TypedConfirmation({ wording, busy, onConfirm, onBack }: TypedConfirmationProps) {
  const [typed, setTyped] = useState("");
  const confirmed = typed === wording.phrase;

  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (confirmed) {
      onConfirm();
    }
  };

  return (
    <form className="lease-cancel" aria-label={wording.formName} onSubmit={submit}>
      <label>
        Type <strong>{wording.phrase}</strong> {wording.purpose}
        <input autoComplete="off" value={typed} onChange={(event) => setTyped(event.target.value)} />
      </label>
      <div className="leases-form-actions">
        <button type="submit" className="btn-small" disabled={busy || !confirmed}>
          {wording.submitLabel}
        </button>
        <button type="button" className="btn-small ghost" onClick={onBack} disabled={busy}>
          {wording.backLabel}
        </button>
      </div>
    </form>
  );
}
