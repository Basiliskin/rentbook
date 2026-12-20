import { useEffect, useState } from "react";
import { errorMessage, type DepositEntryDto, type DepositViewDto } from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { BulkDeleteConfirm } from "./BulkDeleteConfirm";
import { formatDay } from "./leaseDisplay";
import { formatMinor } from "./money";

interface DepositPanelProps {
  call: Call;
  leaseId: number;
  canRecord: boolean;
  busy: boolean;
  onRecord: () => void;
}

export function DepositPanel({ call, leaseId, canRecord, busy, onRecord }: DepositPanelProps) {
  const [view, setView] = useState<DepositViewDto | null>(null);
  const [loads, setLoads] = useState(0);
  const [refusal, setRefusal] = useState<string | null>(null);
  const [confirmingId, setConfirmingId] = useState<number | null>(null);
  const [undoing, setUndoing] = useState(false);

  useEffect(() => {
    let active = true;
    call("get_lease_deposit", { leaseId }).then(
      (loaded) => active && setView(loaded),
      (failure) => active && setRefusal(errorMessage(failure)),
    );
    return () => {
      active = false;
    };
  }, [call, leaseId, loads]);

  const undo = async (entryId: number) => {
    setUndoing(true);
    setRefusal(null);
    try {
      await call("reverse_deposit_hold", { leaseId, entryId });
      setConfirmingId(null);
      setLoads((count) => count + 1);
    } catch (failure) {
      setRefusal(errorMessage(failure));
    } finally {
      setUndoing(false);
    }
  };

  return (
    <section className="deposit" aria-label="Deposit">
      <header className="deposit-head">
        <span className="deposit-title">Deposit</span>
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
                    onYes={() => undo(entry.id)}
                    onCancel={() => setConfirmingId(null)}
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
  const isHold = entry.kind === "Hold";
  const amount = entry.amount === null ? "" : formatMinor(entry.amount, currency);
  return (
    <tr className={entry.reversed ? "deposit-entry-undone" : undefined}>
      <td>
        {isHold ? "Hold" : "Hold reversal"}
        {entry.reversed && <span className="deposit-undone-marker">undone</span>}
      </td>
      <td>{formatDay(entry.date)}</td>
      <td className="num">{amount}</td>
      <td className="num">
        {isHold &&
          !entry.reversed &&
          (confirming ? (
            <BulkDeleteConfirm
              count={1}
              busy={undoing}
              label="Confirm undo"
              question="Undo this Hold? It stays listed as undone."
              onYes={onYes}
              onCancel={onCancel}
            />
          ) : (
            <button
              type="button"
              className="btn-ghost"
              aria-label={`Undo hold of ${amount} received ${formatDay(entry.date)}`}
              disabled={undoing}
              onClick={onUndo}
            >
              Undo
            </button>
          ))}
      </td>
    </tr>
  );
}
