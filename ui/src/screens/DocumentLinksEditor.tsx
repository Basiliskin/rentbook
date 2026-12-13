import { useRef, useState } from "react";
import type { DocumentEntityKind, DocumentLinkDto, RecordRowDto } from "../ipc/contract";

export interface RecordRef {
  kind: DocumentEntityKind;
  id: number;
}

interface DocumentLinksEditorProps {
  links: DocumentLinkDto[];
  /** Every record, in the order browse_documents returns them. */
  records: RecordRowDto[];
  onLink: (record: RecordRef) => Promise<void>;
  onUnlink: (record: RecordRef) => Promise<void>;
}

export const keyOf = ({ kind, id }: RecordRef) => `${kind}-${id}`;

/** A matching row keeps the rows it is nested under, so units with the same name can be told
 *  apart, and the rows nested under it. */
export function matchingRecords(records: RecordRowDto[], searchText: string): RecordRowDto[] {
  const wanted = searchText.trim().toLowerCase();
  const shown = new Set<RecordRowDto>();
  const path: { record: RecordRowDto; matches: boolean }[] = [];
  for (const record of records) {
    path.length = record.depth;
    const matches = record.label.toLowerCase().includes(wanted) || path.some((parent) => parent.matches);
    path.push({ record, matches });
    if (matches) path.forEach((row) => shown.add(row.record));
  }
  return records.filter((record) => shown.has(record));
}

export function DocumentLinksEditor({ links, records, onLink, onUnlink }: DocumentLinksEditorProps) {
  const [searchText, setSearchText] = useState("");
  const changing = useRef(false);
  const linkedKeys = new Set(links.map(keyOf));
  const matching = matchingRecords(records, searchText);

  const change = async (apply: (record: RecordRef) => Promise<void>, { kind, id }: RecordRef) => {
    if (changing.current) return;
    changing.current = true;
    try {
      await apply({ kind, id });
    } finally {
      changing.current = false;
    }
  };

  return (
    <div className="document-links-editor">
      <section aria-labelledby="document-links-current">
        <h3 id="document-links-current">Linked to</h3>
        {links.length === 0 ? (
          <p className="document-links-note">Not linked to any record.</p>
        ) : (
          <ul className="document-links-current" aria-label="Current links">
            {links.map((link) => (
              <li key={keyOf(link)}>
                <span className="document-links-label">{link.label}</span>
                <button
                  type="button"
                  className="btn-ghost"
                  aria-label={`Unlink from ${link.label}`}
                  onClick={() => void change(onUnlink, link)}
                >
                  Unlink
                </button>
              </li>
            ))}
          </ul>
        )}
      </section>
      <section aria-labelledby="document-links-add">
        <h3 id="document-links-add">Link to another record</h3>
        <input
          type="search"
          autoComplete="off"
          placeholder="Search properties, units, leases and tenants"
          aria-label="Search records"
          value={searchText}
          onChange={(event) => setSearchText(event.currentTarget.value)}
        />
        {matching.length === 0 ? (
          <p className="document-links-note" role="status">
            {records.length === 0 ? "No records yet." : `No record matches “${searchText.trim()}”.`}
          </p>
        ) : (
          <ul className="document-links-records" aria-label="Records">
            {matching.map((record) => {
              const linked = linkedKeys.has(keyOf(record));
              return (
                <li key={keyOf(record)}>
                  <button
                    type="button"
                    className={`document-links-depth-${record.depth}`}
                    disabled={linked}
                    onClick={() => void change(onLink, record)}
                  >
                    <span className="document-links-label">{record.label}</span>
                    {linked && <small>Already linked</small>}
                  </button>
                </li>
              );
            })}
          </ul>
        )}
      </section>
    </div>
  );
}
