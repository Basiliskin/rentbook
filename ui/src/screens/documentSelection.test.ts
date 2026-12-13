import { expect, test } from "vitest";
import {
  NOTHING_SELECTED,
  allShownSelected,
  deselectShown,
  keepShown,
  selectAllShown,
  selectRange,
  toggle,
} from "./documentSelection";

const SHOWN = [30, 4, 17, 9, 25];
const sorted = (selection: ReadonlySet<number>) => [...selection];

test("toggle adds an id and removes it again", () => {
  const once = toggle(NOTHING_SELECTED, 4);
  expect(sorted(once)).toEqual([4]);
  expect(sorted(toggle(once, 4))).toEqual([]);
});

test("a range follows the shown order, not the id order, both ways", () => {
  expect(sorted(selectRange(NOTHING_SELECTED, SHOWN, 4, 9))).toEqual([4, 17, 9]);
  expect(sorted(selectRange(NOTHING_SELECTED, SHOWN, 25, 4))).toEqual([4, 17, 9, 25]);
});

test("a range adds to the existing selection", () => {
  expect(sorted(selectRange(new Set([30]), SHOWN, 17, 25))).toEqual([30, 17, 9, 25]);
});

test("a range without a shown anchor selects only the target; an unshown target changes nothing", () => {
  expect(sorted(selectRange(NOTHING_SELECTED, SHOWN, null, 9))).toEqual([9]);
  expect(sorted(selectRange(NOTHING_SELECTED, SHOWN, 99, 9))).toEqual([9]);
  const current = new Set([4]);
  expect(selectRange(current, SHOWN, 4, 99)).toBe(current);
});

test("select all shown and deselect shown leave other ids alone", () => {
  expect(sorted(selectAllShown(new Set([77]), [4, 9]))).toEqual([77, 4, 9]);
  expect(sorted(deselectShown(new Set([77, 4, 9]), [4, 9]))).toEqual([77]);
});

test("keepShown drops ids no longer shown and keeps the same set when nothing changed", () => {
  expect(sorted(keepShown(new Set([30, 8, 9]), SHOWN))).toEqual([30, 9]);
  const current = new Set([30, 9]);
  expect(keepShown(current, SHOWN)).toBe(current);
});

test("allShownSelected is true only when every shown id is selected", () => {
  expect(allShownSelected(new Set(SHOWN), SHOWN)).toBe(true);
  expect(allShownSelected(new Set([30, 4]), SHOWN)).toBe(false);
  expect(allShownSelected(NOTHING_SELECTED, [])).toBe(false);
});
