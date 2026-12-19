import { useEffect, useRef, useState, type ReactNode } from "react";
import type {
  BrowseDocumentsDto,
  DocumentEntityKind,
  DocumentFileType,
  LinkedState,
  RecordRowDto,
} from "../ipc/contract";

export interface RecordPick {
  kind: DocumentEntityKind;
  id: number;
}

export interface DocumentPicks {
  linkedState: LinkedState;
  records: RecordPick[];
  fileTypes: DocumentFileType[];
}

export const NO_PICKS: DocumentPicks = { linkedState: "all", records: [], fileTypes: [] };

const ROLLS_UP = "Includes everything under it.";

const RECORD_KINDS: { kind: DocumentEntityKind; label: string; note: string | null }[] = [
  { kind: "property", label: "Property", note: ROLLS_UP },
  { kind: "unit", label: "Unit", note: ROLLS_UP },
  { kind: "lease", label: "Lease", note: null },
  { kind: "tenant", label: "Tenant", note: null },
  { kind: "expense", label: "Expense", note: null },
  { kind: "vendor", label: "Vendor", note: "Includes its Expenses." },
];

const FILE_TYPES: { type: DocumentFileType; label: string }[] = [
  { type: "image", label: "Images" },
  { type: "pdf", label: "PDFs" },
  { type: "other", label: "Other" },
];

const LINKED_STATES: { state: LinkedState; label: string }[] = [
  { state: "all", label: "All" },
  { state: "unlinked", label: "Unlinked" },
  { state: "linked", label: "Linked" },
];

const samePick = (a: RecordPick, b: RecordPick) => a.kind === b.kind && a.id === b.id;

function summary(name: string, picked: string[]): string {
  if (picked.length === 0) return name;
  const more = picked.length > 1 ? ` +${picked.length - 1}` : "";
  return `${name}: ${picked[0]}${more}`;
}

interface DropdownProps {
  label: string;
  active: boolean;
  disabled?: boolean;
  children: ReactNode;
}

function Dropdown({ label, active, disabled = false, children }: DropdownProps) {
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  const shown = open && !disabled;

  useEffect(() => {
    if (!shown) return;
    const closeOutside = (event: MouseEvent) => {
      if (!ref.current?.contains(event.target as Node)) setOpen(false);
    };
    document.addEventListener("mousedown", closeOutside);
    return () => document.removeEventListener("mousedown", closeOutside);
  }, [shown]);

  return (
    <div
      className="doc-dropdown"
      ref={ref}
      onKeyDown={(event) => {
        if (event.key === "Escape") setOpen(false);
      }}
    >
      <button
        type="button"
        className={active ? "doc-dropdown-button is-active" : "doc-dropdown-button"}
        aria-expanded={shown}
        disabled={disabled}
        onClick={() => setOpen((was) => !was)}
      >
        {label}
      </button>
      {shown && (
        <div className="doc-dropdown-pop" role="group" aria-label={label}>
          {children}
        </div>
      )}
    </div>
  );
}

interface OptionProps {
  label: string;
  detail?: string | null;
  count: number;
  hidden?: boolean;
  checked: boolean;
  onToggle: () => void;
}

function Option({ label, detail, count, hidden = false, checked, onToggle }: OptionProps) {
  return (
    <label className="doc-option">
      <input type="checkbox" checked={checked} onChange={onToggle} />
      <span className="doc-option-text">
        <span>
          {label}
          {hidden && <span className="pill pill-ended doc-option-hidden">hidden</span>}
        </span>
        {detail && <small className="doc-option-parent">{detail}</small>}
      </span>
      <small className="doc-option-count">{count}</small>
    </label>
  );
}

function Chip({ label, onRemove }: { label: string; onRemove: () => void }) {
  return (
    <span className="doc-chip">
      {label}
      <button type="button" aria-label={`Remove ${label}`} onClick={onRemove}>
        ✕
      </button>
    </span>
  );
}

interface DocumentFilterBarProps {
  browsed: BrowseDocumentsDto | null;
  searchText: string;
  picks: DocumentPicks;
  onSearchText: (text: string) => void;
  onPicks: (picks: DocumentPicks) => void;
  onClearAll: () => void;
}

export function DocumentFilterBar({ browsed, searchText, picks, onSearchText, onPicks, onClearAll }: DocumentFilterBarProps) {
  const records = browsed?.records ?? [];
  const recordOf = (pick: RecordPick): RecordRowDto | undefined => records.find((row) => samePick(row, pick));
  const unlinked = picks.linkedState === "unlinked";
  const filtering = searchText !== "" || picks.linkedState !== "all" || picks.records.length > 0 || picks.fileTypes.length > 0;

  const chooseLinkedState = (linkedState: LinkedState) =>
    onPicks({ ...picks, linkedState, records: linkedState === "unlinked" ? [] : picks.records });

  const toggleRecord = (pick: RecordPick) =>
    onPicks({
      ...picks,
      records: picks.records.some((picked) => samePick(picked, pick))
        ? picks.records.filter((picked) => !samePick(picked, pick))
        : [...picks.records, pick],
    });

  const toggleType = (type: DocumentFileType) =>
    onPicks({
      ...picks,
      fileTypes: picks.fileTypes.includes(type)
        ? picks.fileTypes.filter((picked) => picked !== type)
        : [...picks.fileTypes, type],
    });

  const typeLabel = (type: DocumentFileType) => FILE_TYPES.find((option) => option.type === type)?.label ?? type;
  const linkedLabel = (state: LinkedState) => LINKED_STATES.find((option) => option.state === state)?.label ?? state;

  return (
    <div className="doc-filter-bar">
      <div className="doc-filter-bar-row">
        <input
          type="search"
          className="doc-filter-bar-search"
          placeholder="Search by name or note"
          aria-label="Search documents by name or note"
          value={searchText}
          onChange={(event) => onSearchText(event.currentTarget.value)}
        />
        <div className="doc-segmented" role="group" aria-label="Linked state">
          {LINKED_STATES.map(({ state, label }) => (
            <button
              key={state}
              type="button"
              aria-pressed={picks.linkedState === state}
              onClick={() => chooseLinkedState(state)}
            >
              {label}
              {state === "unlinked" && browsed && <b className="doc-segmented-count">{browsed.unlinkedCount}</b>}
            </button>
          ))}
        </div>
        {RECORD_KINDS.map(({ kind, label, note }) => {
          const rows = records.filter((row) => row.kind === kind);
          const picked = picks.records.filter((pick) => pick.kind === kind);
          const pickedLabels = picked.map((pick) => recordOf(pick)?.label ?? `#${pick.id}`);
          return (
            <Dropdown key={kind} label={summary(label, pickedLabels)} active={picked.length > 0} disabled={unlinked}>
              {rows.length === 0 ? (
                <p className="doc-dropdown-note">Nothing to pick yet.</p>
              ) : (
                rows.map((row) => (
                  <Option
                    key={row.id}
                    label={row.label}
                    detail={row.parentLabel}
                    count={row.count}
                    hidden={row.hidden}
                    checked={picked.some((pick) => pick.id === row.id)}
                    onToggle={() => toggleRecord({ kind, id: row.id })}
                  />
                ))
              )}
              {note && <p className="doc-dropdown-note">{note}</p>}
            </Dropdown>
          );
        })}
        <Dropdown
          label={summary("Type", picks.fileTypes.map(typeLabel))}
          active={picks.fileTypes.length > 0}
        >
          {FILE_TYPES.map(({ type, label }) => (
            <Option
              key={type}
              label={label}
              count={browsed?.typeCounts[type] ?? 0}
              checked={picks.fileTypes.includes(type)}
              onToggle={() => toggleType(type)}
            />
          ))}
        </Dropdown>
      </div>
      {filtering && (
        <div className="doc-filter-bar-active">
          {browsed && (
            <span className="doc-filter-bar-shown">
              {browsed.documents.length} of {browsed.totalCount}
            </span>
          )}
          {picks.linkedState !== "all" && (
            <Chip label={linkedLabel(picks.linkedState)} onRemove={() => chooseLinkedState("all")} />
          )}
          {picks.records.map((pick) => (
            <Chip
              key={`${pick.kind}-${pick.id}`}
              label={recordOf(pick)?.label ?? `#${pick.id}`}
              onRemove={() => toggleRecord(pick)}
            />
          ))}
          {picks.fileTypes.map((type) => (
            <Chip key={type} label={typeLabel(type)} onRemove={() => toggleType(type)} />
          ))}
          <button type="button" className="btn-ghost doc-filter-bar-clear" onClick={onClearAll}>
            Clear all
          </button>
        </div>
      )}
    </div>
  );
}
