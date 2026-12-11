import { useEffect, useState } from "react";
import { errorMessage, type LedgerEntryKind, type LedgerViewDto } from "../ipc/contract";
import type { Call } from "../ipc/invoke";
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

interface LedgerPanelProps {
  call: Call;
  leaseId: number;
  currency: string;
  onRefusal: (message: string | null) => void;
}

export function LedgerPanel({ call, leaseId, currency, onRefusal }: LedgerPanelProps) {
  const [view, setView] = useState<LedgerViewDto | null>(null);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    let active = true;
    setView(null);
    setFailed(false);
    call("get_lease_ledger", { leaseId }).then(
      (loaded) => active && setView(loaded),
      (failure) => {
        if (!active) return;
        setFailed(true);
        onRefusal(errorMessage(failure));
      },
    );
    return () => {
      active = false;
    };
  }, [call, leaseId, onRefusal]);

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
          </tr>
        </thead>
        <tbody>
          {view.lines.map((line, index) => (
            <tr key={index} className={line.pending ? "ledger-line-pending" : undefined}>
              <td>
                {KIND_LABELS[line.kind]}
                {line.pending && <span className="ledger-pending-marker">pending</span>}
              </td>
              <td>{line.date}</td>
              <td>{line.period ?? ""}</td>
              <td className="num">{formatMinor(line.amount, currency)}</td>
              <td className="num">{formatMinor(line.runningBalance, currency)}</td>
            </tr>
          ))}
        </tbody>
        <tfoot>
          <tr className="ledger-closing-row">
            <th scope="row" colSpan={4}>
              Closing balance
            </th>
            <td className="num">{formatMinor(view.closingBalance, currency)}</td>
          </tr>
        </tfoot>
      </table>
    </section>
  );
}
