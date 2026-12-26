import { useEffect, useState } from "react";
import { errorMessage, type LedgerEntryKind, type LedgerLineDto, type LedgerViewDto } from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { BulkDeleteConfirm } from "./BulkDeleteConfirm";
import { formatMinor } from "./money";

const KIND_LABELS: Record<LedgerEntryKind, string> = {
  OpeningBalance: "Opening balance",
  RentCharge: "Rent charge",
  Payment: "Payment",
  Adjustment: "Adjustment",
  Reversal: "Reversal",
  WriteOff: "Write-off",
  DepositTransfer: "Deposit transfer",
};

const RENT_CHARGE_WARNING =
  " That month's rent will not be charged again automatically; an adjustment can add it back." +
  " Money that covered the charge, including a write-off or deposit money, pays other charges or becomes credit.";

function lineName(line: LedgerLineDto, currency: string): string {
  return `${KIND_LABELS[line.kind].toLowerCase()} of ${formatMinor(line.amount, currency)} dated ${line.date}`;
}

function undoQuestion(line: LedgerLineDto, currency: string): string {
  const question = `Undo the ${lineName(line, currency)}? This is permanent, and the line stays listed as undone.`;
  return line.kind === "RentCharge" ? question + RENT_CHARGE_WARNING : question;
}

interface LedgerPanelProps {
  call: Call;
  leaseId: number;
  currency: string;
  onRefusal: (message: string | null) => void;
}

export function LedgerPanel({ call, leaseId, currency, onRefusal }: LedgerPanelProps) {
  const [view, setView] = useState<LedgerViewDto | null>(null);
  const [failed, setFailed] = useState(false);
  const [loads, setLoads] = useState(0);
  const [confirmingId, setConfirmingId] = useState<number | null>(null);
  const [undoing, setUndoing] = useState(false);

  useEffect(() => {
    let active = true;
    call("get_lease_ledger", { leaseId }).then(
      (loaded) => {
        if (!active) return;
        setView(loaded);
        setUndoing(false);
      },
      (failure) => {
        if (!active) return;
        setFailed(true);
        const reason = errorMessage(failure);
        onRefusal(loads > 0 ? `The line was undone, but the ledger could not be loaded again: ${reason}` : reason);
      },
    );
    return () => {
      active = false;
    };
  }, [call, leaseId, onRefusal, loads]);

  // Undo stays disabled until the reloaded lines arrive, because the old ones no longer match the ledger.
  const undo = async (entryId: number) => {
    setUndoing(true);
    onRefusal(null);
    try {
      await call("reverse_ledger_entry", { leaseId, entryId });
      setConfirmingId(null);
      setLoads((count) => count + 1);
    } catch (failure) {
      onRefusal(errorMessage(failure));
      setUndoing(false);
    }
  };

  if (failed) return null;
  if (view === null) return <p className="ledger-loading">Loading ledger…</p>;
  if (view.lines.length === 0) {
    return (
      <section className="ledger" aria-label="Ledger">
        <p className="ledger-empty">No ledger entries yet.</p>
        <p className="ledger-closing">
          <span>Closing balance</span>
          <span className="num">{formatMinor(view.closingBalance, currency)}</span>
        </p>
      </section>
    );
  }

  return (
    <section className="ledger" aria-label="Ledger">
      <table className="table ledger-table" aria-label="Ledger lines">
        <thead>
          <tr>
            <th>Entry</th>
            <th>Date</th>
            <th>Period</th>
            <th className="num">Amount</th>
            <th className="num">Balance</th>
            <th aria-label="Actions" />
          </tr>
        </thead>
        <tbody>
          {view.lines.map((line, index) => (
            <LedgerRow
              key={index}
              line={line}
              currency={currency}
              confirming={line.entryId !== null && confirmingId === line.entryId}
              undoing={undoing}
              onUndo={setConfirmingId}
              onYes={undo}
              onCancel={() => {
                if (!undoing) setConfirmingId(null);
              }}
            />
          ))}
        </tbody>
        <tfoot>
          <tr className="ledger-closing-row">
            <th scope="row" colSpan={4}>
              Closing balance
            </th>
            <td className="num">{formatMinor(view.closingBalance, currency)}</td>
            <td />
          </tr>
        </tfoot>
      </table>
    </section>
  );
}

interface LedgerRowProps {
  line: LedgerLineDto;
  currency: string;
  confirming: boolean;
  undoing: boolean;
  onUndo: (entryId: number) => void;
  onYes: (entryId: number) => void;
  onCancel: () => void;
}

function LedgerRow({ line, currency, confirming, undoing, onUndo, onYes, onCancel }: LedgerRowProps) {
  const { entryId } = line;
  const undoable = line.canUndo && entryId !== null;
  const lineClass = line.pending ? "ledger-line-pending" : line.reversed ? "ledger-line-undone" : undefined;
  return (
    <>
      <tr className={lineClass}>
        <td>
          {KIND_LABELS[line.kind]}
          {line.pending && <span className="ledger-pending-marker">pending</span>}
          {line.reversed && <span className="ledger-undone-marker">undone</span>}
          {line.note && <span className="ledger-line-note">{line.note}</span>}
        </td>
        <td>{line.date}</td>
        <td>{line.period ?? ""}</td>
        <td className="num">{formatMinor(line.amount, currency)}</td>
        <td className="num">{formatMinor(line.runningBalance, currency)}</td>
        <td className="ledger-actions">
          {undoable && !confirming && (
            <button
              type="button"
              className="btn-ghost"
              aria-label={`Undo ${lineName(line, currency)}`}
              disabled={undoing}
              onClick={() => onUndo(entryId)}
            >
              Undo
            </button>
          )}
        </td>
      </tr>
      {undoable && confirming && (
        <tr className="ledger-confirm-row">
          <td colSpan={6}>
            <BulkDeleteConfirm
              count={1}
              busy={undoing}
              label="Confirm undo"
              question={undoQuestion(line, currency)}
              onYes={() => onYes(entryId)}
              onCancel={onCancel}
            />
          </td>
        </tr>
      )}
    </>
  );
}
