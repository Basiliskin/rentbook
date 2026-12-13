export type Selection = ReadonlySet<number>;

export const NOTHING_SELECTED: Selection = new Set();

export function toggle(selection: Selection, id: number): Selection {
  const next = new Set(selection);
  if (!next.delete(id)) next.add(id);
  return next;
}

export function selectRange(
  selection: Selection,
  shown: readonly number[],
  anchor: number | null,
  target: number,
): Selection {
  const to = shown.indexOf(target);
  const from = anchor === null ? -1 : shown.indexOf(anchor);
  if (to === -1) return selection;
  if (from === -1) return new Set([...selection, target]);
  const [start, end] = from <= to ? [from, to] : [to, from];
  return new Set([...selection, ...shown.slice(start, end + 1)]);
}

export function selectAllShown(selection: Selection, shown: readonly number[]): Selection {
  return new Set([...selection, ...shown]);
}

export function deselectShown(selection: Selection, shown: readonly number[]): Selection {
  const hidden = new Set(shown);
  return new Set([...selection].filter((id) => !hidden.has(id)));
}

export function keepShown(selection: Selection, shown: readonly number[]): Selection {
  const visible = new Set(shown);
  const kept = [...selection].filter((id) => visible.has(id));
  return kept.length === selection.size ? selection : new Set(kept);
}

export function allShownSelected(selection: Selection, shown: readonly number[]): boolean {
  return shown.length > 0 && shown.every((id) => selection.has(id));
}
