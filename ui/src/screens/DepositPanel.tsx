import { useEffect, useState } from "react";
import { errorMessage, type DepositEntryDto, type DepositEntryKind, type DepositViewDto } from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { BulkDeleteConfirm } from "./BulkDeleteConfirm";
import { formatDay } from "./leaseDisplay";
import { formatMinor } from "./money";
import { DEDUCTION_LABELS } from "./RecordDeductionForm";

const KIND_LABELS: Record<DepositEntryKind, string> = {
  Hold: "Hold",
  HoldReversal: "Hold reversal",
  Deduction: "Deduction",
  DeductionReversal: "Deduction reversal",
  Refund: "Refund",
  RefundReversal: "Refund reversal",
};

const amountOf = (entry: DepositEntryDto, currency: string) =>
  entry.amount === null ? "" : formatMinor(entry.amount, currency);

function entryName(entry: DepositEntryDto, currency: string): string {
  const amount = amountOf(entry, currency);
  const day = formatDay(entry.date);
  if (entry.kind === "Hold") return `hold of ${amount} received ${day}`;
  if (entry.kind === "Refund") return `refund of ${amount} paid back ${day}`;
  const reason = entry.deductionKind ? ` (${DEDUCTION_LABELS[entry.deductionKind].toLowerCase()})` : "";
  return `${KIND_LABELS[entry.kind].toLowerCase()}${reason} of ${amount} dated ${day}`;
}

function undoQuestion(entry: DepositEntryDto, currency: string): string {
  const effect = entry.deductionKind === "UnpaidRent" ? " The rent it paid becomes unpaid again." : "";
  return `Undo the ${entryName(entry, currency)}?${effect} It stays listed as undone.`;
}

interface DepositPanelProps {
  call: Call;
  leaseId: number;
  canRecord: boolean;
  busy: boolean;
  onRecord: () => void;
  onDeduct: () => void;
  onRefund: () => void;
  /** Called after a successful undo, which can change the lease's Ledger too. */
  onUndone: () => void;
}

export function DepositPanel({
  call,
  leaseId,
  canRecord,
  busy,
  onRecord,
  onDeduct,
  onRefund,
  onUndone,
}: DepositPanelProps) {
  const [view, setView] = useState<DepositViewDto | null>(null);
  const [loads, setLoads] = useState(0);
  const [refusal, setRefusal] = useState<string | null>(null);
  const [confirmingId, setConfirmingId] = useState<number | null>(null);
  const [undoing, setUndoing] = useState(false);

  useEffect(() => {
    let active = true;
    call("get_lease_deposit", { leaseId }).then(
      (loaded) => {
        if (!active) return;
        setView(loaded);
        setUndoing(false);
      },
      (failure) => {
        if (!active) return;
        const reason = errorMessage(failure);
        setRefusal(loads > 0 ? `The undo was saved, but the deposit could not be loaded again: ${reason}` : reason);
      },
    );
    return () => {
      active = false;
    };
  }, [call, leaseId, loads]);

  // Undo stays disabled until the reloaded entries arrive, because the old ones are out of date.
  const undo = async ({ id: entryId, kind }: DepositEntryDto) => {
    setUndoing(true);
    setRefusal(null);
    try {
      await call(kind === "Hold" ? "reverse_deposit_hold" : "reverse_deposit_settlement", { leaseId, entryId });
    } catch (failure) {
      setRefusal(errorMessage(failure));
      setUndoing(false);
      return;
    }
    setConfirmingId(null);
    setLoads((count) => count + 1);
    onUndone();
  };

  return (
    <section className="deposit" aria-label="Deposit">
      <header className="deposit-head">
        <span className="deposit-title">Deposit</span>
        <div className="deposit-actions">
          {canRecord && (
            <button
              type="button"
              className="btn-secondary btn-compact"
              aria-label={`Record deposit received for lease ${leaseId}`}
              disabled={busy}
              onClick={onRecord}
            >
              Record deposit received
            </button>
          )}
          {view?.canSettle && (
            <>
              <button
                type="button"
                className="btn-secondary btn-compact"
                aria-label={`Record deduction for lease ${leaseId}`}
                disabled={busy}
                onClick={onDeduct}
              >
                Record deduction
              </button>
              <button
                type="button"
                className="btn-secondary btn-compact"
                aria-label={`Record refund for lease ${leaseId}`}
                disabled={busy}
                onClick={onRefund}
              >
                Record refund
              </button>
            </>
          )}
        </div>
      </header>
      {refusal && (
        <p role="alert" className="deposit-refusal">
          {refusal}
        </p>
      )}
      {view === null ? (
        !refusal && <p className="deposit-loading">Loading deposit…</p>
      ) : (
        <>
          <dl className="deposit-totals">
            <div>
              <dt>Agreed deposit</dt>
              <dd className="num">{formatMinor(view.agreed, view.currency)}</dd>
            </div>
            <div>
              <dt>Held</dt>
              <dd className="num">{formatMinor(view.held, view.currency)}</dd>
            </div>
            <div>
              <dt>Still to come</dt>
              <dd className="num">{formatMinor(view.stillToCome, view.currency)}</dd>
            </div>
          </dl>
          {view.entries.length === 0 ? (
            <p className="deposit-empty">No deposit received yet.</p>
          ) : (
            <table className="table deposit-table" aria-label="Deposit entries">
              <thead>
                <tr>
                  <th>Entry</th>
                  <th>Date</th>
                  <th className="num">Amount</th>
                  <th aria-label="Actions" />
                </tr>
              </thead>
              <tbody>
                {view.entries.map((entry) => (
                  <DepositEntryRow
                    key={entry.id}
                    entry={entry}
                    currency={view.currency}
                    confirming={confirmingId === entry.id}
                    undoing={undoing}
                    onUndo={() => setConfirmingId(entry.id)}
                    onYes={() => undo(entry)}
                    onCancel={() => {
                      if (!undoing) setConfirmingId(null);
                    }}
                  />
                ))}
              </tbody>
            </table>
          )}
        </>
      )}
    </section>
  );
}

interface DepositEntryRowProps {
  entry: DepositEntryDto;
  currency: string;
  confirming: boolean;
  undoing: boolean;
  onUndo: () => void;
  onYes: () => void;
  onCancel: () => void;
}

function DepositEntryRow({ entry, currency, confirming, undoing, onUndo, onYes, onCancel }: DepositEntryRowProps) {
  const isConfirming = entry.canUndo && confirming;
  return (
    <>
      <tr className={entry.reversed ? "deposit-entry-undone" : undefined}>
        <td>
          {KIND_LABELS[entry.kind]}
          {entry.deductionKind && `: ${DEDUCTION_LABELS[entry.deductionKind]}`}
          {entry.reversed && <span className="deposit-undone-marker">undone</span>}
          {entry.note && <span className="deposit-entry-detail">{entry.note}</span>}
          {entry.evidence.length > 0 && (
            <span className="deposit-entry-detail">
              Evidence: {entry.evidence.map((document) => document.name).join(", ")}
            </span>
          )}
        </td>
        <td>{formatDay(entry.date)}</td>
        <td className="num">{amountOf(entry, currency)}</td>
        <td className="num">
          {entry.canUndo && !isConfirming && (
            <button
              type="button"
              className="btn-ghost"
              aria-label={`Undo ${entryName(entry, currency)}`}
              disabled={undoing}
              onClick={onUndo}
            >
              Undo
            </button>
          )}
        </td>
      </tr>
      {isConfirming && (
        <tr className="deposit-confirm-row">
          <td colSpan={4}>
            <BulkDeleteConfirm
              count={1}
              busy={undoing}
              label="Confirm undo"
              question={undoQuestion(entry, currency)}
              onYes={onYes}
              onCancel={onCancel}
            />
          </td>
        </tr>
      )}
    </>
  );
}
