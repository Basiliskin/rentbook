import { useState, type KeyboardEvent } from "react";
import { errorMessage, type DocumentDto, type LinkChangeInput, type RecordRowDto } from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { keyOf, matchingRecords, type RecordRef } from "./recordRefs";

interface DocumentLinkDialogProps {
  call: Call;
  documents: DocumentDto[];
  /** Every record, in the order browse_documents returns them. */
  records: RecordRowDto[];
  onApplied: () => void;
  onClose: () => void;
}

type RowState = boolean | "mixed";

function linkedCount(documents: DocumentDto[], record: RecordRef): number {
  return documents.filter((document) =>
    document.links.some((link) => link.kind === record.kind && link.id === record.id),
  ).length;
}

function currentState(linked: number, total: number): RowState {
  if (linked === total) return true;
  return linked === 0 ? false : "mixed";
}

function nextStaged(current: RowState, staged: boolean | undefined): boolean | undefined {
  if (current === "mixed") return staged === undefined ? true : staged ? false : undefined;
  return staged === undefined ? !current : undefined;
}

export function DocumentLinkDialog({ call, documents, records, onApplied, onClose }: DocumentLinkDialogProps) {
  const [searchText, setSearchText] = useState("");
  const [staged, setStaged] = useState<ReadonlyMap<string, LinkChangeInput>>(new Map());
  const [refusal, setRefusal] = useState<string | null>(null);
  const [applying, setApplying] = useState(false);
  const total = documents.length;
  const matching = matchingRecords(records, searchText);

  const stage = (record: RecordRef, current: RowState) => {
    const key = keyOf(record);
    const next = nextStaged(current, staged.get(key)?.link);
    setStaged((changes) => {
      const updated = new Map(changes);
      if (next === undefined) updated.delete(key);
      else updated.set(key, { kind: record.kind, entityId: record.id, link: next });
      return updated;
    });
  };

  const apply = async () => {
    setApplying(true);
    setRefusal(null);
    try {
      await call("bulk_link_documents", {
        documentIds: documents.map((document) => document.id),
        changes: [...staged.values()],
      });
    } catch (failure) {
      setRefusal(errorMessage(failure));
      setApplying(false);
      return;
    }
    onApplied();
  };

  // Stopped here so that Escape closes the dialog and not a window around it.
  const closeOnEscape = (event: KeyboardEvent) => {
    if (event.key !== "Escape") return;
    event.stopPropagation();
    onClose();
  };

  return (
    <div className="document-link-dialog-scrim">
      <div
        className="document-link-dialog"
        role="dialog"
        aria-modal="true"
        aria-label={`Link ${total} documents`}
        onKeyDown={closeOnEscape}
      >
        <h2>Link {total} documents to…</h2>
        <input
          type="search"
          autoComplete="off"
          autoFocus
          placeholder="Search properties, units, leases, tenants, expenses and vendors"
          aria-label="Search records"
          value={searchText}
          onChange={(event) => setSearchText(event.currentTarget.value)}
        />
        {matching.length === 0 ? (
          <p className="document-links-note" role="status">
            {records.length === 0 ? "No records yet." : `No record matches “${searchText.trim()}”.`}
          </p>
        ) : (
          <ul className="document-links-records document-link-dialog-records" aria-label="Records">
            {matching.map((record) => {
              const linked = linkedCount(documents, record);
              const current = currentState(linked, total);
              const change = staged.get(keyOf(record));
              const shown = change === undefined ? current : change.link;
              return (
                <li key={keyOf(record)}>
                  <button
                    type="button"
                    role="checkbox"
                    aria-checked={shown}
                    className={`document-links-depth-${record.depth}`}
                    onClick={() => stage(record, current)}
                  >
                    <span className="document-link-dialog-box" aria-hidden="true" />
                    <span className="document-links-label">{record.label}</span>
                    {record.depth === 0 && record.parentLabel && <small>{record.parentLabel}</small>}
                    {record.hidden && <span className="pill pill-ended">hidden</span>}
                    {shown === "mixed" && <small>on {linked} of {total}</small>}
                    {change && <small className="document-link-dialog-staged">{change.link ? "will link" : "will unlink"}</small>}
                  </button>
                </li>
              );
            })}
          </ul>
        )}
        {refusal && (
          <p className="document-link-dialog-error" role="alert">
            {refusal}
          </p>
        )}
        <div className="document-link-dialog-actions">
          <button type="button" className="btn-ghost" onClick={onClose}>
            Cancel
          </button>
          <button type="button" className="btn-primary" disabled={staged.size === 0 || applying} onClick={() => void apply()}>
            Apply to {total} documents
          </button>
        </div>
      </div>
    </div>
  );
}
