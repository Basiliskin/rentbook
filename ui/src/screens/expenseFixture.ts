import { render } from "@testing-library/react";
import { createElement } from "react";
import { vi } from "vitest";
import type {
  CommandName,
  ExpenseCategoryRowDto,
  ExpenseRowDto,
  ExpensesYearDto,
  PropertyDto,
  VendorChoiceDto,
} from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { ExpensesScreen } from "./ExpensesScreen";
import { noRawCall, PROPERTY } from "./leaseFixture";

export const SECOND_PROPERTY: PropertyDto = {
  id: 2,
  address: { ...PROPERTY.address, street: "Made-up Rd", houseNumber: "9" },
  units: [{ id: 20, label: "Top floor", specs: { beds: null, baths: null, areaSqm: null, notes: null } }],
};

export const ROOF: ExpenseRowDto = {
  id: 7,
  categoryId: 1,
  category: "Repair",
  propertyId: 1,
  unitId: 10,
  propertyLabel: "Invented St 1, Haifa, IL",
  unitLabel: "A",
  amountMinor: 45050,
  paidOn: "2026-03-02",
  note: "roof leak",
  vendorId: 3,
  vendorName: "Invented Roofing",
  vendorHidden: false,
};

export const ACCOUNTANT: ExpenseRowDto = {
  id: 8,
  categoryId: 6,
  category: "Accountant",
  propertyId: null,
  unitId: null,
  propertyLabel: null,
  unitLabel: null,
  amountMinor: 120000,
  paidOn: "2026-11-20",
  note: null,
  vendorId: null,
  vendorName: null,
  vendorHidden: null,
};

export const BOILER: ExpenseRowDto = {
  ...ROOF,
  id: 9,
  categoryId: 9,
  category: "Other",
  amountMinor: 30000,
  paidOn: "2026-06-15",
  note: "invented boiler service",
  vendorId: 5,
  vendorName: "Made-up Heating",
  vendorHidden: true,
};

export const CATEGORIES: ExpenseCategoryRowDto[] = [
  "Repair",
  "Insurance",
  "Property tax",
  "Building fees",
  "Agent fees",
  "Accountant",
  "Bank fees",
  "Mortgage interest",
  "Other",
].map((name, index) => ({ id: index + 1, name, builtIn: true, inUse: false }));

export const VISIBLE_CHOICES: VendorChoiceDto[] = [
  { id: 4, name: "Fictional Plumbing", hidden: false },
  { id: 3, name: "Invented Roofing", hidden: false },
];

export function yearOf(year: number, expenses: ExpenseRowDto[], totalMinor: number): ExpensesYearDto {
  return { year, years: [2026, 2025], expenses, totalMinor, currency: "ILS" };
}

type Answer = (args: unknown) => Promise<unknown>;

export function renderExpenses(
  listExpenses: Answer,
  answers: Partial<Record<CommandName, Answer>> = {},
  openRequest = 0,
) {
  const call = vi.fn((command: CommandName, args?: unknown) => {
    if (command === "list_expenses") return listExpenses(args);
    if (command === "list_properties") return Promise.resolve([PROPERTY, SECOND_PROPERTY]);
    if (command === "list_expense_categories" && !answers[command]) return Promise.resolve(CATEGORIES);
    return answers[command]?.(args) ?? Promise.resolve([]);
  });
  render(createElement(ExpensesScreen, { call: call as unknown as Call, callRaw: noRawCall, openRequest }));
  return call;
}
