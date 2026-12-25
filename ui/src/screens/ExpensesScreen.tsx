import { useCallback, useEffect, useState } from "react";
import {
  errorMessage,
  type ExpenseCategoryRowDto,
  type ExpenseInput,
  type ExpenseRowDto,
  type ExpensesYearDto,
  type PropertyDto,
  type VendorChoiceDto,
} from "../ipc/contract";
import type { Call, RawCall } from "../ipc/invoke";
import { BulkDeleteConfirm } from "./BulkDeleteConfirm";
import { DocumentsPanel } from "./DocumentsPanel";
import { ExpenseForm } from "./ExpenseForm";
import { formatMinor } from "./money";
import { SlideOver } from "./SlideOver";

interface ExpensesScreenProps {
  call: Call;
  callRaw: RawCall;
  openRequest?: number;
}

type Panel =
  | { kind: "record" }
  | { kind: "edit"; expense: ExpenseRowDto }
  | { kind: "documents"; expenseId: number };

interface VendorChoices {
  expenseId: number | null;
  choices: VendorChoiceDto[];
}

export function ExpensesScreen({ call, callRaw, openRequest = 0 }: ExpensesScreenProps) {
  const [shown, setShown] = useState<ExpensesYearDto | null>(null);
  const [properties, setProperties] = useState<PropertyDto[]>([]);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [panel, setPanel] = useState<Panel | null>(null);
  const [refusal, setRefusal] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [deleting, setDeleting] = useState<number | null>(null);
  const [vendorChoices, setVendorChoices] = useState<VendorChoices | null>(null);
  const [categories, setCategories] = useState<ExpenseCategoryRowDto[] | null>(null);

  const formExpenseId = panel?.kind === "record" ? null : panel?.kind === "edit" ? panel.expense.id : undefined;

  const load = useCallback(
    async (year: number | null) => {
      setLoadError(null);
      try {
        setShown(await call("list_expenses", { year }));
      } catch (failure) {
        setLoadError(errorMessage(failure));
      }
    },
    [call],
  );

  useEffect(() => {
    void load(null);
    call("list_properties").then(setProperties, (failure) => setLoadError(errorMessage(failure)));
  }, [call, load]);

  const openPanel = useCallback((next: Panel) => {
    setRefusal(null);
    setPanel(next);
  }, []);

  useEffect(() => {
    if (formExpenseId === undefined) return;
    let current = true;
    call("vendor_choices", { expenseId: formExpenseId }).then(
      (choices) => current && setVendorChoices({ expenseId: formExpenseId, choices }),
      (failure) => current && setRefusal(errorMessage(failure)),
    );
    return () => {
      current = false;
    };
  }, [call, formExpenseId]);

  const formOpen = formExpenseId !== undefined;
  useEffect(() => {
    setCategories(null);
    if (!formOpen) return;
    let current = true;
    call("list_expense_categories").then(
      (rows) => current && setCategories(rows),
      (failure) => current && setRefusal(errorMessage(failure)),
    );
    return () => {
      current = false;
    };
  }, [call, formOpen]);

  useEffect(() => {
    if (openRequest > 0) openPanel({ kind: "record" });
  }, [openRequest, openPanel]);

  const closePanel = () => {
    setRefusal(null);
    setPanel(null);
  };

  const reload = () => load(shown?.year ?? null);

  const save = async (change: () => Promise<unknown>) => {
    setBusy(true);
    setRefusal(null);
    try {
      await change();
    } catch (failure) {
      setRefusal(errorMessage(failure));
      setBusy(false);
      return;
    }
    setPanel(null);
    setBusy(false);
    await reload();
  };

  const remove = async (expenseId: number) => {
    setBusy(true);
    try {
      await call("delete_expense", { expenseId });
    } catch (failure) {
      setLoadError(errorMessage(failure));
      setBusy(false);
      return;
    }
    setDeleting(null);
    setBusy(false);
    await reload();
  };

  const form = (title: string, initial: ExpenseRowDto | null, send: (details: ExpenseInput) => Promise<unknown>) => (
    <SlideOver title={title} refusal={refusal} onClose={closePanel}>
      <ExpenseForm
        key={initial?.id ?? "new"}
        title={title}
        initial={initial}
        properties={properties}
        categories={categories}
        vendorChoices={vendorChoices?.expenseId === (initial?.id ?? null) ? vendorChoices.choices : []}
        currency={shown?.currency ?? ""}
        busy={busy}
        onInvalid={setRefusal}
        onSubmit={(details) => void save(() => send(details))}
        onCancel={closePanel}
      />
    </SlideOver>
  );

  return (
    <section className="expenses" aria-labelledby="expenses-title">
      <h2 id="expenses-title" className="expenses-title">
        Expenses
      </h2>
      {loadError && (
        <p className="expenses-error" role="alert">
          {loadError}
        </p>
      )}
      {shown === null ? (
        !loadError && <p>Loading…</p>
      ) : (
        <>
          <div className="expenses-bar">
            <label>
              Year
              <select value={shown.year} onChange={(event) => void load(yearFrom(shown.years, event.target.value))}>
                {shown.years.map((year) => (
                  <option key={year} value={year}>
                    {year}
                  </option>
                ))}
              </select>
            </label>
            <p className="expenses-total">
              Total paid in {shown.year}: <strong>{formatMinor(shown.totalMinor, shown.currency)}</strong>
            </p>
          </div>
          {shown.expenses.length === 0 ? (
            <p>No expenses in {shown.year}.</p>
          ) : (
            <section className="card flush">
              <table className="table" aria-label="Expenses">
                <thead>
                  <tr>
                    <th>Date paid</th>
                    <th>Category</th>
                    <th>Property</th>
                    <th>Vendor</th>
                    <th className="num">Amount</th>
                    <th />
                  </tr>
                </thead>
                <tbody>
                  {shown.expenses.map((expense) => (
                    <ExpenseRow
                      key={expense.id}
                      expense={expense}
                      currency={shown.currency}
                      confirming={deleting === expense.id}
                      busy={busy}
                      onEdit={() => openPanel({ kind: "edit", expense })}
                      onDocuments={() => openPanel({ kind: "documents", expenseId: expense.id })}
                      onDelete={() => setDeleting(expense.id)}
                      onConfirmDelete={() => void remove(expense.id)}
                      onCancelDelete={() => setDeleting(null)}
                    />
                  ))}
                </tbody>
              </table>
            </section>
          )}
        </>
      )}
      {panel?.kind === "record" && form("Record expense", null, (details) => call("record_expense", { details }))}
      {panel?.kind === "edit" &&
        form("Edit expense", panel.expense, (details) =>
          call("edit_expense", { expenseId: panel.expense.id, details }),
        )}
      {panel?.kind === "documents" && (
        <SlideOver title="Documents" refusal={refusal} onClose={closePanel}>
          <DocumentsPanel
            call={call}
            callRaw={callRaw}
            entityKind="expense"
            entityId={panel.expenseId}
            onRefusal={setRefusal}
          />
        </SlideOver>
      )}
    </section>
  );
}

function yearFrom(years: number[], value: string): number | null {
  return years.find((year) => String(year) === value) ?? null;
}

function placeOf(expense: ExpenseRowDto): string {
  if (expense.propertyLabel === null) return "General";
  return expense.unitLabel === null ? expense.propertyLabel : `${expense.propertyLabel} — ${expense.unitLabel}`;
}

interface ExpenseRowProps {
  expense: ExpenseRowDto;
  currency: string;
  confirming: boolean;
  busy: boolean;
  onEdit: () => void;
  onDocuments: () => void;
  onDelete: () => void;
  onConfirmDelete: () => void;
  onCancelDelete: () => void;
}

function ExpenseRow({
  expense,
  currency,
  confirming,
  busy,
  onEdit,
  onDocuments,
  onDelete,
  onConfirmDelete,
  onCancelDelete,
}: ExpenseRowProps) {
  const name = `${expense.category} paid ${expense.paidOn}`;
  return (
    <tr>
      <td>{expense.paidOn}</td>
      <td className="strong">
        {expense.category}
        {expense.note && <small className="expenses-note">{expense.note}</small>}
      </td>
      <td className="muted">{placeOf(expense)}</td>
      <td>
        {expense.vendorName}
        {expense.vendorHidden && <span className="pill pill-ended expenses-vendor-hidden">hidden</span>}
      </td>
      <td className="num">{formatMinor(expense.amountMinor, currency)}</td>
      <td className="num">
        {confirming ? (
          <BulkDeleteConfirm
            count={1}
            busy={busy}
            question="Delete this expense? Its documents are kept."
            onYes={onConfirmDelete}
            onCancel={onCancelDelete}
          />
        ) : (
          <>
            <button type="button" className="btn-ghost" aria-label={`Edit expense ${name}`} onClick={onEdit}>
              Edit
            </button>
            <button
              type="button"
              className="btn-ghost"
              aria-label={`Documents for expense ${name}`}
              onClick={onDocuments}
            >
              Documents
            </button>
            <button type="button" className="btn-ghost" aria-label={`Delete expense ${name}`} onClick={onDelete}>
              Delete
            </button>
          </>
        )}
      </td>
    </tr>
  );
}
