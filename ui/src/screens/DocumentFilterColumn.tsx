import type { BrowseDocumentsDto, DocumentEntityKind } from "../ipc/contract";

export type DocumentFilter =
  | { kind: "all" }
  | { kind: "unlinked" }
  | { kind: "record"; recordKind: DocumentEntityKind; recordId: number };

interface DocumentFilterColumnProps {
  browsed: BrowseDocumentsDto | null;
  filter: DocumentFilter;
  searchText: string;
  onSearchText: (text: string) => void;
  onFilter: (filter: DocumentFilter) => void;
}

interface FilterRowProps {
  label: string;
  count: number;
  depth: number;
  active: boolean;
  onSelect: () => void;
}

function FilterRow({ label, count, depth, active, onSelect }: FilterRowProps) {
  return (
    <li>
      <button
        type="button"
        className={`doc-filter-row doc-filter-depth-${depth}`}
        aria-pressed={active}
        onClick={onSelect}
      >
        <span className="doc-filter-label">{label}</span>
        <span className="doc-filter-count">{count}</span>
      </button>
    </li>
  );
}

export function DocumentFilterColumn({ browsed, filter, searchText, onSearchText, onFilter }: DocumentFilterColumnProps) {
  return (
    <aside className="doc-filter" aria-label="Filter documents">
      <input
        type="search"
        className="doc-filter-search"
        placeholder="Search documents"
        aria-label="Search documents"
        value={searchText}
        onChange={(event) => onSearchText(event.currentTarget.value)}
      />
      {browsed === null ? (
        <p className="doc-gallery-note">Loading…</p>
      ) : (
        <ul className="doc-filter-list">
          <FilterRow
            label="All"
            count={browsed.totalCount}
            depth={0}
            active={filter.kind === "all"}
            onSelect={() => onFilter({ kind: "all" })}
          />
          <FilterRow
            label="Unlinked only"
            count={browsed.unlinkedCount}
            depth={0}
            active={filter.kind === "unlinked"}
            onSelect={() => onFilter({ kind: "unlinked" })}
          />
          {browsed.records.map((record) => (
            <FilterRow
              key={`${record.kind}-${record.id}`}
              label={record.label}
              count={record.count}
              depth={record.depth}
              active={filter.kind === "record" && filter.recordKind === record.kind && filter.recordId === record.id}
              onSelect={() => onFilter({ kind: "record", recordKind: record.kind, recordId: record.id })}
            />
          ))}
        </ul>
      )}
    </aside>
  );
}
