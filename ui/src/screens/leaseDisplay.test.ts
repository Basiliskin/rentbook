import { describe, expect, test } from "vitest";
import type { LeaseDisplayStatus, LeaseRowDto, PropertyDto, TenantDto, TermRemaining } from "../ipc/contract";
import { currentLeaseCount, formatDay, tenantNames, termLeftText, unitName, unitStatus } from "./leaseDisplay";

const PROPERTIES: PropertyDto[] = [
  {
    id: 1,
    address: {
      street: "Invented St",
      houseNumber: "1",
      city: "Haifa",
      postalCode: null,
      country: "IL",
      needsReview: false,
      preservedLines: [],
    },
    units: [{ id: 7, label: "B", specs: { beds: null, baths: null, areaSqm: null, notes: null } }],
  },
];

const TENANTS: TenantDto[] = [
  { id: 1, displayName: "Dana Example", phone: null, email: null, notes: null },
  { id: 2, displayName: "Omer Sample", phone: null, email: null, notes: null },
];

let nextId = 100;
function lease(
  displayStatus: LeaseDisplayStatus,
  overrides: Partial<LeaseRowDto> = {},
): LeaseRowDto {
  return {
    id: nextId++,
    unitId: 7,
    tenantIds: [1],
    start: "2026-01-01",
    end: "2026-12-31",
    currentRent: 450000,
    currency: "ILS",
    dueDay: 1,
    deposit: 0,
    displayStatus,
    isHoldover: false,
    renewalStart: null,
    renewalEnd: null,
    hasPendingRenewal: false,
    needsTrackingStart: false,
    noticeDays: null,
    noticeDeadline: null,
    endingSoon: false,
    termRemaining: null,
    ...overrides,
  };
}

describe("unitName", () => {
  test("a known unit reads as its formatted address, an em dash and the unit label", () => {
    expect(unitName(PROPERTIES, 7)).toBe("Invented St 1, Haifa, IL — B");
  });

  test("an unknown unit falls back to its id", () => {
    expect(unitName(PROPERTIES, 99)).toBe("Unit 99");
  });
});

describe("tenantNames", () => {
  test("known names join with a comma in the order of the ids given", () => {
    expect(tenantNames(TENANTS, [2, 1])).toBe("Omer Sample, Dana Example");
  });

  test("an unknown tenant falls back to its id in place", () => {
    expect(tenantNames(TENANTS, [1, 42, 2])).toBe("Dana Example, Tenant 42, Omer Sample");
  });
});

describe("unitStatus", () => {
  test.each([
    ["Active", "Signed"],
    ["Active", "Draft"],
    ["Signed", "Draft"],
  ] as const)("%s beats %s whichever comes first", (higher, lower) => {
    const winner = lease(higher);
    const loser = lease(lower);
    for (const leases of [
      [loser, winner],
      [winner, loser],
    ]) {
      const result = unitStatus(7, leases);
      expect(result.status).toBe(higher);
      expect(result.lease?.id).toBe(winner.id);
    }
  });

  test("an active lease in holdover shows Holdover and returns that lease", () => {
    const holdover = lease("Active", { isHoldover: true });
    const result = unitStatus(7, [lease("Draft"), holdover]);
    expect(result.status).toBe("Holdover");
    expect(result.lease?.id).toBe(holdover.id);
  });

  test.each(["Signed", "Draft"] as const)("a %s lease carrying isHoldover keeps its own status", (status) => {
    const row = lease(status, { isHoldover: true });
    const result = unitStatus(7, [row]);
    expect(result.status).toBe(status);
    expect(result.lease?.id).toBe(row.id);
  });

  test("a unit with only ended and cancelled leases is vacant", () => {
    expect(unitStatus(7, [lease("Cancelled"), lease("Ended")])).toEqual({ status: "Vacant" });
    expect(unitStatus(7, [])).toEqual({ status: "Vacant" });
  });

  test("leases on another unit never affect the result", () => {
    expect(unitStatus(7, [lease("Active", { unitId: 8 })])).toEqual({ status: "Vacant" });
    const draft = lease("Draft");
    const result = unitStatus(7, [lease("Active", { unitId: 8 }), draft]);
    expect(result.status).toBe("Draft");
    expect(result.lease?.id).toBe(draft.id);
  });
});

describe("currentLeaseCount", () => {
  test("counts draft, signed and active (holdover included) but not ended or cancelled", () => {
    const leases = [
      lease("Draft"),
      lease("Signed"),
      lease("Active", { isHoldover: true }),
      lease("Ended"),
      lease("Cancelled"),
    ];
    expect(currentLeaseCount(1, leases)).toBe(3);
  });

  test("a shared lease counts once for each of its tenants", () => {
    const leases = [lease("Active", { tenantIds: [1, 2] })];
    expect(currentLeaseCount(1, leases)).toBe(1);
    expect(currentLeaseCount(2, leases)).toBe(1);
  });

  test("a tenant on no leases has zero", () => {
    expect(currentLeaseCount(3, [lease("Active")])).toBe(0);
  });
});

test("formatDay writes an ISO day as day, short month and year", () => {
  expect(formatDay("2026-06-01")).toBe("1 Jun 2026");
  expect(formatDay("2027-12-31")).toBe("31 Dec 2027");
});

test.each<[TermRemaining, string]>([
  [{ kind: "startsOn", start: "2026-06-01" }, "starts 1 Jun 2026"],
  [{ kind: "monthsLeft", months: 11 }, "11 months left"],
  [{ kind: "monthsLeft", months: 5 }, "5 months left"],
  [{ kind: "monthsLeft", months: 1 }, "1 month left"],
  [{ kind: "endsThisMonth" }, "ends this month"],
  [{ kind: "termOver" }, "term over"],
])("termLeftText words %o as '%s'", (value, text) => {
  expect(termLeftText(value)).toBe(text);
});
