import { useCallback, useEffect, useState } from "react";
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
import { AdjustmentForm } from "./AdjustmentForm";
import { ChangeRentForm, changeRentRefusal } from "./ChangeRentForm";
import { DraftLeaseForm } from "./DraftLeaseForm";
import { EndLeaseForm, endLeaseRefusal } from "./EndLeaseForm";
import { tenantNames, unitName } from "./leaseDisplay";
import { LeaseDetail, leaseStatusLabel } from "./LeaseDetail";
import { formatMinor } from "./money";
import { PostRentButton } from "./PostRentButton";
import { RecordDeductionForm } from "./RecordDeductionForm";
import { RecordDepositForm } from "./RecordDepositForm";
import { RecordPaymentForm, recordPaymentRefusal } from "./RecordPaymentForm";
import { RecordRefundForm } from "./RecordRefundForm";
import { RenewForm, renewLeaseRefusal } from "./RenewForm";
import { SetNoticePeriodForm, setNoticePeriodRefusal } from "./SetNoticePeriodForm";
import { SlideOver } from "./SlideOver";
import { TrackingStartForm, trackingStartRefusal } from "./TrackingStartForm";
import { TypedConfirmation, type ConfirmationWording } from "./TypedConfirmation";

interface LeasesScreenProps {
  call: Call;
  callRaw: RawCall;
  openRequest?: number;
  openLeaseId?: number;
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
  | { kind: "addAdjustment"; lease: LeaseRowDto }
  | { kind: "setTrackingStart"; lease: LeaseRowDto }
  | { kind: "depositReceived"; lease: LeaseRowDto }
  | { kind: "recordDeduction"; lease: LeaseRowDto }
  | { kind: "recordRefund"; lease: LeaseRowDto }
  | { kind: "setNoticePeriod"; lease: LeaseRowDto };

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
      return { unitLabel: unit.label, address: formatAddress(property.address) };
    }
  }
  return { unitLabel: `Unit ${unitId}`, address: null };
}

function tenantList(tenants: TenantDto[], tenantIds: number[]): string[] {
  return tenantIds.map((id) => tenants.find((tenant) => tenant.id === id)?.displayName ?? `Tenant ${id}`);
}

export function LeasesScreen({ call, callRaw, openRequest = 0, openLeaseId }: LeasesScreenProps) {
  const [records, setRecords] = useState<Records | null>(null);
  const [filter, setFilter] = useState<Filter>("All");
  const [cancellingId, setCancellingId] = useState<number | null>(null);
  const [discardingId, setDiscardingId] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [panel, setPanel] = useState<Panel | null>(null);
  const [panelRefusal, setPanelRefusal] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [selectedId, setSelectedId] = useState<number | null>(openLeaseId ?? null);
  const [version, setVersion] = useState(0);

  const reload = useCallback(async () => {
    const [leases, properties, tenants] = await Promise.all([
      call("list_leases"),
      call("list_properties"),
      call("list_tenants"),
    ]);
    setRecords({ leases, properties, tenants });
    setVersion((count) => count + 1);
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
  const selected = shown.find((lease) => lease.id === selectedId) ?? shown[0];

  const confirmationFor = (lease: LeaseRowDto) =>
    discardingId === lease.id && lease.displayStatus === "Draft" ? (
      <TypedConfirmation
        wording={discardWording(lease.id)}
        busy={busy}
        onConfirm={() => change(() => call("discard_lease", { leaseId: lease.id }), discardRefusal)}
        onBack={() => setDiscardingId(null)}
      />
    ) : cancellingId === lease.id && lease.displayStatus === "Signed" ? (
      <TypedConfirmation
        wording={cancelWording(lease.id)}
        busy={busy}
        onConfirm={() => change(() => call("cancel_lease", { leaseId: lease.id }))}
        onBack={() => setCancellingId(null)}
      />
    ) : null;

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
          {shown.length === 0 || !selected ? (
            <p className="leases-none">No leases match this filter.</p>
          ) : (
            <div className="lease-browser">
              <ul className="lease-list" aria-label="Leases">
                {shown.map((lease) => (
                  <li key={lease.id}>
                    <LeaseListItem
                      lease={lease}
                      records={records}
                      selected={lease.id === selected.id}
                      onSelect={() => setSelectedId(lease.id)}
                    />
                  </li>
                ))}
              </ul>
              <LeaseDetail
                key={selected.id}
                lease={selected}
                {...unitPlace(records.properties, selected.unitId)}
                tenants={tenantList(records.tenants, selected.tenantIds)}
                busy={busy}
                confirmation={confirmationFor(selected)}
                version={version}
                call={call}
                callRaw={callRaw}
                onSign={() => change(() => call("sign_lease", { leaseId: selected.id }))}
                onStartDiscard={() => setDiscardingId(selected.id)}
                onStartCancel={() => setCancellingId(selected.id)}
                onOpen={(kind) => openPanel({ kind, lease: selected })}
              />
            </div>
          )}
        </section>
      )}
      {panel?.kind === "draft" && records && (
        <SlideOver title="Draft lease" refusal={panelRefusal} onClose={closePanel}>
          <DraftLeaseForm
            currency={records.leases[0]?.currency}
            properties={records.properties}
            tenants={records.tenants}
            suggest={(start) => call("suggest_draft_term", { start })}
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
      {panel?.kind === "addAdjustment" && records && (
        <SlideOver title="Add adjustment" refusal={panelRefusal} onClose={closePanel}>
          <AdjustmentForm
            unit={unitName(records.properties, panel.lease.unitId)}
            tenants={tenantNames(records.tenants, panel.lease.tenantIds)}
            busy={busy}
            onInvalid={setPanelRefusal}
            onCancel={closePanel}
            onSubmit={(adjustment) =>
              submitPanel(() => call("add_lease_adjustment", { leaseId: panel.lease.id, ...adjustment }), errorMessage)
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
      {panel?.kind === "depositReceived" && records && (
        <SlideOver title="Record deposit received" refusal={panelRefusal} onClose={closePanel}>
          <RecordDepositForm
            unit={unitName(records.properties, panel.lease.unitId)}
            tenants={tenantNames(records.tenants, panel.lease.tenantIds)}
            busy={busy}
            onInvalid={setPanelRefusal}
            onCancel={closePanel}
            onSubmit={(received) =>
              submitPanel(() => call("record_deposit_hold", { leaseId: panel.lease.id, ...received }), errorMessage)
            }
          />
        </SlideOver>
      )}
      {panel?.kind === "recordDeduction" && records && (
        <SlideOver title="Record deduction" refusal={panelRefusal} onClose={closePanel}>
          <RecordDeductionForm
            call={call}
            unit={unitName(records.properties, panel.lease.unitId)}
            tenants={tenantNames(records.tenants, panel.lease.tenantIds)}
            busy={busy}
            onInvalid={setPanelRefusal}
            onCancel={closePanel}
            onSubmit={(deduction) =>
              submitPanel(
                () => call("record_deposit_deduction", { leaseId: panel.lease.id, ...deduction }),
                errorMessage,
              )
            }
          />
        </SlideOver>
      )}
      {panel?.kind === "recordRefund" && records && (
        <SlideOver title="Record refund" refusal={panelRefusal} onClose={closePanel}>
          <RecordRefundForm
            unit={unitName(records.properties, panel.lease.unitId)}
            tenants={tenantNames(records.tenants, panel.lease.tenantIds)}
            busy={busy}
            onInvalid={setPanelRefusal}
            onCancel={closePanel}
            onSubmit={(refund) =>
              submitPanel(() => call("record_deposit_refund", { leaseId: panel.lease.id, ...refund }), errorMessage)
            }
          />
        </SlideOver>
      )}
      {panel?.kind === "setNoticePeriod" && records && (
        <SlideOver title="Set notice period" refusal={panelRefusal} onClose={closePanel}>
          <SetNoticePeriodForm
            unit={unitName(records.properties, panel.lease.unitId)}
            tenants={tenantNames(records.tenants, panel.lease.tenantIds)}
            noticeDays={panel.lease.noticeDays}
            busy={busy}
            onInvalid={setPanelRefusal}
            onCancel={closePanel}
            onSubmit={(noticeDays) =>
              submitPanel(() => call("set_notice_period", { leaseId: panel.lease.id, noticeDays }), setNoticePeriodRefusal)
            }
          />
        </SlideOver>
      )}
    </section>
  );
}

interface LeaseListItemProps {
  lease: LeaseRowDto;
  records: Records;
  selected: boolean;
  onSelect: () => void;
}

function LeaseListItem({ lease, records, selected, onSelect }: LeaseListItemProps) {
  const place = unitPlace(records.properties, lease.unitId);
  const status = leaseStatusLabel(lease);
  return (
    <button
      type="button"
      className="lease-list-item"
      aria-label={`Lease ${lease.id}`}
      aria-pressed={selected}
      onClick={onSelect}
    >
      <span className="lease-list-line">
        <span className="lease-list-unit">
          {place.unitLabel}
          {lease.needsTrackingStart && <span className="lease-list-attention" title="Needs tracking start" />}
          {lease.endingSoon && <span className="pill pill-ending-soon">Ending soon</span>}
        </span>
        <span className="lease-list-rent">{formatMinor(lease.currentRent, lease.currency)}</span>
      </span>
      <span className="lease-list-line">
        <span className="lease-list-tenants">{tenantNames(records.tenants, lease.tenantIds)}</span>
        <span className={`lease-list-status status-${status.toLowerCase()}`}>{status}</span>
      </span>
    </button>
  );
}
