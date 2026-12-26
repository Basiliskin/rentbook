import { useCallback, useState, type ReactNode } from "react";
import type { LeaseDisplayStatus, LeaseRowDto } from "../ipc/contract";
import type { Call, RawCall } from "../ipc/invoke";
import { DepositPanel } from "./DepositPanel";
import { DocumentsPanel } from "./DocumentsPanel";
import { formatDay, termLeftText } from "./leaseDisplay";
import { LedgerPanel } from "./LedgerPanel";
import { formatMinor } from "./money";

export type LeasePanelKind =
  | "end"
  | "changeRent"
  | "renew"
  | "recordPayment"
  | "addAdjustment"
  | "setTrackingStart"
  | "depositReceived"
  | "recordDeduction"
  | "recordRefund"
  | "setNoticePeriod";

const RENT_CHANGEABLE: ReadonlySet<LeaseDisplayStatus> = new Set(["Draft", "Signed", "Active"]);

export const canRecordPayment = (lease: LeaseRowDto) =>
  (lease.displayStatus === "Active" || lease.displayStatus === "Ended") && !lease.needsTrackingStart;

export const leaseStatusLabel = (lease: LeaseRowDto) => (lease.isHoldover ? "Holdover" : lease.displayStatus);

interface LeaseDetailProps {
  lease: LeaseRowDto;
  unitLabel: string;
  address: string | null;
  tenants: string[];
  busy: boolean;
  /** The typed discard/cancel confirmation; while shown it replaces the lease's actions. */
  confirmation: ReactNode | null;
  /** Bumped after every reload so the inline ledger fetches again. */
  version: number;
  call: Call;
  callRaw: RawCall;
  onSign: () => void;
  onStartDiscard: () => void;
  onStartCancel: () => void;
  onOpen: (kind: LeasePanelKind) => void;
}

interface NextStep {
  label: string;
  ariaLabel: string;
  reason: string;
  run: () => void;
}

export function LeaseDetail({
  lease,
  unitLabel,
  address,
  tenants,
  busy,
  confirmation,
  version,
  call,
  callRaw,
  onSign,
  onStartDiscard,
  onStartCancel,
  onOpen,
}: LeaseDetailProps) {
  const [tab, setTab] = useState<"ledger" | "documents">("ledger");
  const [refusal, setRefusal] = useState<string | null>(null);
  const [depositUndos, setDepositUndos] = useState(0);
  const onRefusal = useCallback((message: string | null) => setRefusal(message), []);
  const status = lease.displayStatus;
  const id = lease.id;

  let next: NextStep | null = null;
  if (lease.needsTrackingStart) {
    next = {
      label: "Set tracking start",
      ariaLabel: `Set tracking start for lease ${id}`,
      reason: "Rent can't be posted until you choose the month Rentbook starts tracking this lease from.",
      run: () => onOpen("setTrackingStart"),
    };
  } else if (status === "Draft") {
    next = {
      label: "Sign lease",
      ariaLabel: `Sign lease ${id}`,
      reason: "This lease is a draft. Sign it once the tenants have agreed to the terms.",
      run: onSign,
    };
  }

  const showTab = (name: "ledger" | "documents") => {
    if (name === tab) return;
    setTab(name);
    setRefusal(null);
  };

  const reloadLedger = () => {
    setDepositUndos((count) => count + 1);
    if (tab === "ledger") setRefusal(null);
  };

  return (
    <article className="lease-detail" aria-label={`Lease ${id}`}>
      <header className="lease-detail-head">
        <div className="lease-detail-place">
          <div className="lease-detail-title">
            <h3>{unitLabel}</h3>
            <span className={`pill pill-${leaseStatusLabel(lease).toLowerCase()}`}>{leaseStatusLabel(lease)}</span>
            {lease.endingSoon && <span className="pill pill-ending-soon">Ending soon</span>}
          </div>
          {address && <p className="lease-detail-address">{address}</p>}
        </div>
        {!confirmation && (
          <div className="lease-detail-actions">
            {canRecordPayment(lease) && (
              <button
                type="button"
                className="btn-primary btn-compact"
                aria-label={`Record payment for lease ${id}`}
                disabled={busy}
                onClick={() => onOpen("recordPayment")}
              >
                Record payment
              </button>
            )}
            {canRecordPayment(lease) && (
              <button
                type="button"
                className="btn-secondary btn-compact"
                aria-label={`Add adjustment for lease ${id}`}
                disabled={busy}
                onClick={() => onOpen("addAdjustment")}
              >
                Add adjustment
              </button>
            )}
            {status === "Draft" && lease.needsTrackingStart && (
              <button
                type="button"
                className="btn-secondary btn-compact"
                aria-label={`Sign lease ${id}`}
                disabled={busy}
                onClick={onSign}
              >
                Sign
              </button>
            )}
            {status === "Active" &&
              (lease.hasPendingRenewal ? (
                <span className="lease-note">Renewal pending</span>
              ) : (
                <button
                  type="button"
                  className="btn-secondary btn-compact"
                  aria-label={`Renew lease ${id}`}
                  disabled={busy}
                  onClick={() => onOpen("renew")}
                >
                  Renew
                </button>
              ))}
            {RENT_CHANGEABLE.has(status) && (
              <button
                type="button"
                className="btn-secondary btn-compact"
                aria-label={`Change rent for lease ${id}`}
                disabled={busy}
                onClick={() => onOpen("changeRent")}
              >
                Change rent
              </button>
            )}
            {RENT_CHANGEABLE.has(status) && (
              <button
                type="button"
                className="btn-secondary btn-compact"
                aria-label={`Set notice period for lease ${id}`}
                disabled={busy}
                onClick={() => onOpen("setNoticePeriod")}
              >
                Set notice period
              </button>
            )}
            {status === "Active" && (
              <button
                type="button"
                className="btn-danger btn-compact"
                aria-label={`End lease ${id}`}
                disabled={busy}
                onClick={() => onOpen("end")}
              >
                End lease
              </button>
            )}
            {status === "Signed" && (
              <button
                type="button"
                className="btn-danger btn-compact"
                aria-label={`Cancel lease ${id}`}
                onClick={onStartCancel}
              >
                Cancel lease
              </button>
            )}
            {status === "Draft" && (
              <button
                type="button"
                className="btn-danger btn-compact"
                aria-label={`Discard lease ${id}`}
                disabled={busy}
                onClick={onStartDiscard}
              >
                Discard
              </button>
            )}
          </div>
        )}
      </header>

      {confirmation && <div className="lease-detail-confirm">{confirmation}</div>}

      {next && !confirmation && (
        <div className="lease-next-step">
          <div>
            <strong>Next step</strong>
            <p>{next.reason}</p>
          </div>
          <button type="button" className="btn-primary" aria-label={next.ariaLabel} disabled={busy} onClick={next.run}>
            {next.label}
          </button>
        </div>
      )}

      <dl className="lease-facts">
        <div>
          <dt>Tenants</dt>
          <dd>
            {tenants.map((name, index) => (
              <div key={index}>{name}</div>
            ))}
          </dd>
        </div>
        <div>
          <dt>Term</dt>
          <dd>
            {formatDay(lease.start)} – {formatDay(lease.end)}
            {lease.termRemaining && <small>{termLeftText(lease.termRemaining)}</small>}
          </dd>
        </div>
        {lease.noticeDays !== null && (
          <div>
            <dt>Notice period</dt>
            <dd>
              {lease.noticeDays} days
              {lease.noticeDeadline && <small>Notice Deadline: {formatDay(lease.noticeDeadline)}</small>}
            </dd>
          </div>
        )}
        <div>
          <dt>Rent</dt>
          <dd>
            {formatMinor(lease.currentRent, lease.currency)}
            <small>due on day {lease.dueDay}</small>
          </dd>
        </div>
        <div>
          <dt>Deposit</dt>
          <dd>{formatMinor(lease.deposit, lease.currency)}</dd>
        </div>
      </dl>

      <DepositPanel
        key={version}
        call={call}
        leaseId={id}
        canRecord={status !== "Draft"}
        busy={busy}
        onRecord={() => onOpen("depositReceived")}
        onDeduct={() => onOpen("recordDeduction")}
        onRefund={() => onOpen("recordRefund")}
        onUndone={reloadLedger}
      />

      <div className="lease-tabs" role="tablist" aria-label="Lease records">
        <button type="button" role="tab" aria-selected={tab === "ledger"} onClick={() => showTab("ledger")}>
          Ledger
        </button>
        <button type="button" role="tab" aria-selected={tab === "documents"} onClick={() => showTab("documents")}>
          Documents
        </button>
      </div>
      <div className="lease-tabpanel" role="tabpanel" aria-label={tab === "ledger" ? "Ledger" : "Documents"}>
        {refusal && (
          <p role="alert" className="lease-tab-refusal">
            {refusal}
          </p>
        )}
        {tab === "ledger" ? (
          <LedgerPanel
            key={`${version}-${depositUndos}`}
            call={call}
            leaseId={id}
            currency={lease.currency}
            onRefusal={onRefusal}
          />
        ) : (
          <DocumentsPanel call={call} callRaw={callRaw} entityKind="lease" entityId={id} onRefusal={onRefusal} />
        )}
      </div>
    </article>
  );
}
