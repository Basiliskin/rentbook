import type { DocumentEntityKind, RecordRowDto } from "../ipc/contract";

export interface RecordRef {
  kind: DocumentEntityKind;
  id: number;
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
