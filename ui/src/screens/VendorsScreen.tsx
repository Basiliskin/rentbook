import { useCallback, useEffect, useState } from "react";
import { errorMessage, type VendorExpensesDto, type VendorInput, type VendorRowDto } from "../ipc/contract";
import type { Call, RawCall } from "../ipc/invoke";
import { BulkDeleteConfirm } from "./BulkDeleteConfirm";
import { DocumentsPanel } from "./DocumentsPanel";
import { formatMinor } from "./money";
import { SlideOver } from "./SlideOver";
import { VendorForm } from "./VendorForm";

interface VendorsScreenProps {
  call: Call;
  callRaw: RawCall;
  openRequest?: number;
}

type Panel =
  | { kind: "add" }
  | { kind: "edit"; vendor: VendorRowDto }
  | { kind: "documents"; vendor: VendorRowDto }
  | { kind: "expenses"; vendor: VendorRowDto };

export function VendorsScreen({ call, callRaw, openRequest = 0 }: VendorsScreenProps) {
  const [vendors, setVendors] = useState<VendorRowDto[] | null>(null);
  const [showHidden, setShowHidden] = useState(false);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [panel, setPanel] = useState<Panel | null>(null);
  const [refusal, setRefusal] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [deleting, setDeleting] = useState<number | null>(null);

  const reload = useCallback(async () => {
    try {
      setVendors(await call("list_vendors", { showHidden }));
    } catch (failure) {
      setLoadError(errorMessage(failure));
    }
  }, [call, showHidden]);

  useEffect(() => {
    void reload();
  }, [reload]);

  const openPanel = useCallback((next: Panel) => {
    setRefusal(null);
    setPanel(next);
  }, []);

  useEffect(() => {
    if (openRequest > 0) openPanel({ kind: "add" });
  }, [openRequest, openPanel]);

  const closePanel = () => {
    setRefusal(null);
    setPanel(null);
  };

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

  const applyRowChange = async (change: () => Promise<unknown>) => {
    setBusy(true);
    setLoadError(null);
    try {
      await change();
    } catch (failure) {
      setLoadError(errorMessage(failure));
      setBusy(false);
      return;
    }
    setDeleting(null);
    setBusy(false);
    await reload();
  };

  const form = (title: string, initial: VendorRowDto | null, send: (details: VendorInput) => Promise<unknown>) => (
    <SlideOver title={title} refusal={refusal} onClose={closePanel}>
      <VendorForm
        key={initial?.id ?? "new"}
        title={title}
        initial={initial}
        busy={busy}
        onSubmit={(details) => void save(() => send(details))}
        onCancel={closePanel}
      />
    </SlideOver>
  );

  return (
    <section className="vendors" aria-labelledby="vendors-title">
      <h2 id="vendors-title" className="vendors-title">
        Vendors
      </h2>
      {loadError && (
        <p className="vendors-error" role="alert">
          {loadError}
        </p>
      )}
      <label className="vendors-show-hidden">
        <input type="checkbox" checked={showHidden} onChange={(event) => setShowHidden(event.target.checked)} />
        Show hidden
      </label>
      {vendors === null ? (
        !loadError && <p>Loading…</p>
      ) : vendors.length === 0 ? (
        <p>No vendors yet.</p>
      ) : (
        <section className="card flush">
          <table className="table" aria-label="Vendors">
            <thead>
              <tr>
                <th>Name</th>
                <th>Phone</th>
                <th>Email</th>
                <th>Business number</th>
                <th />
              </tr>
            </thead>
            <tbody>
              {vendors.map((vendor) => (
                <VendorRow
                  key={vendor.id}
                  vendor={vendor}
                  confirming={deleting === vendor.id}
                  busy={busy}
                  onEdit={() => openPanel({ kind: "edit", vendor })}
                  onDocuments={() => openPanel({ kind: "documents", vendor })}
                  onExpenses={() => openPanel({ kind: "expenses", vendor })}
                  onHidden={(hidden) =>
                    void applyRowChange(() => call("set_vendor_hidden", { vendorId: vendor.id, hidden }))
                  }
                  onDelete={() => setDeleting(vendor.id)}
                  onConfirmDelete={() => void applyRowChange(() => call("delete_vendor", { vendorId: vendor.id }))}
                  onCancelDelete={() => setDeleting(null)}
                />
              ))}
            </tbody>
          </table>
        </section>
      )}
      {panel?.kind === "add" && form("Add vendor", null, (details) => call("add_vendor", { details }))}
      {panel?.kind === "edit" &&
        form(`Edit vendor ${panel.vendor.name}`, panel.vendor, (details) =>
          call("edit_vendor", { vendorId: panel.vendor.id, details }),
        )}
      {panel?.kind === "documents" && (
        <SlideOver title={`Documents for ${panel.vendor.name}`} refusal={refusal} onClose={closePanel}>
          <DocumentsPanel
            call={call}
            callRaw={callRaw}
            entityKind="vendor"
            entityId={panel.vendor.id}
            onRefusal={setRefusal}
          />
        </SlideOver>
      )}
      {panel?.kind === "expenses" && (
        <SlideOver title={`Expenses for ${panel.vendor.name}`} onClose={closePanel}>
          <VendorExpenses call={call} vendorId={panel.vendor.id} />
        </SlideOver>
      )}
    </section>
  );
}

interface VendorRowProps {
  vendor: VendorRowDto;
  confirming: boolean;
  busy: boolean;
  onEdit: () => void;
  onDocuments: () => void;
  onExpenses: () => void;
  onHidden: (hidden: boolean) => void;
  onDelete: () => void;
  onConfirmDelete: () => void;
  onCancelDelete: () => void;
}

function VendorRow({
  vendor,
  confirming,
  busy,
  onEdit,
  onDocuments,
  onExpenses,
  onHidden,
  onDelete,
  onConfirmDelete,
  onCancelDelete,
}: VendorRowProps) {
  const name = vendor.name;
  return (
    <tr>
      <td className="strong">
        {name}
        {vendor.hidden && <span className="pill pill-ended vendors-hidden">hidden</span>}
      </td>
      <td className="muted">{vendor.phone ?? "—"}</td>
      <td className="muted">{vendor.email ?? "—"}</td>
      <td className="muted">{vendor.businessNumber ?? "—"}</td>
      <td className="num">
        {confirming ? (
          <BulkDeleteConfirm
            count={1}
            busy={busy}
            question="Delete this vendor? Its documents are kept."
            onYes={onConfirmDelete}
            onCancel={onCancelDelete}
          />
        ) : (
          <>
            <button type="button" className="btn-ghost" aria-label={`Edit vendor ${name}`} onClick={onEdit}>
              Edit
            </button>
            <button type="button" className="btn-ghost" aria-label={`Documents for vendor ${name}`} onClick={onDocuments}>
              Documents
            </button>
            <button type="button" className="btn-ghost" aria-label={`Expenses for vendor ${name}`} onClick={onExpenses}>
              Expenses
            </button>
            <button
              type="button"
              className="btn-ghost"
              aria-label={`${vendor.hidden ? "Unhide" : "Hide"} vendor ${name}`}
              disabled={busy}
              onClick={() => onHidden(!vendor.hidden)}
            >
              {vendor.hidden ? "Unhide" : "Hide"}
            </button>
            {vendor.deletable && (
              <button type="button" className="btn-ghost" aria-label={`Delete vendor ${name}`} onClick={onDelete}>
                Delete
              </button>
            )}
          </>
        )}
      </td>
    </tr>
  );
}

interface VendorExpensesProps {
  call: Call;
  vendorId: number;
}

function VendorExpenses({ call, vendorId }: VendorExpensesProps) {
  const [shown, setShown] = useState<VendorExpensesDto | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);

  const load = useCallback(
    async (year: number | null) => {
      setLoadError(null);
      try {
        setShown(await call("vendor_expenses", { vendorId, year }));
      } catch (failure) {
        setLoadError(errorMessage(failure));
      }
    },
    [call, vendorId],
  );

  useEffect(() => {
    void load(null);
  }, [load]);

  if (loadError) {
    return (
      <p className="vendors-error" role="alert">
        {loadError}
      </p>
    );
  }
  if (shown === null) return <p>Loading…</p>;

  return (
    <div className="vendors-expenses">
      <div className="vendors-expenses-bar">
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
        <p className="vendors-expenses-total">
          Total paid in {shown.year}: <strong>{formatMinor(shown.totalMinor, shown.currency)}</strong>
        </p>
      </div>
      {shown.expenses.length === 0 ? (
        <p>No expenses for this vendor in {shown.year}.</p>
      ) : (
        <table className="table" aria-label="Vendor expenses">
          <thead>
            <tr>
              <th>Date paid</th>
              <th>Category</th>
              <th className="num">Amount</th>
            </tr>
          </thead>
          <tbody>
            {shown.expenses.map((expense) => (
              <tr key={expense.id}>
                <td>{expense.paidOn}</td>
                <td>{expense.category}</td>
                <td className="num">{formatMinor(expense.amountMinor, shown.currency)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </div>
  );
}

function yearFrom(years: number[], value: string): number | null {
  return years.find((year) => String(year) === value) ?? null;
}
