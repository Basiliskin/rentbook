import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { AttentionItemDto, OverviewSummaryDto } from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { OverviewScreen, type OpenTarget } from "./OverviewScreen";

afterEach(cleanup);

const ALL_KINDS: AttentionItemDto[] = [
  {
    kind: "addressNeedsReview",
    propertyId: 4,
    addressLabel: "Old Mill Lane 9, Haifa",
    tenantNames: [],
  },
  {
    kind: "holdover",
    leaseId: 11,
    addressLabel: "Herzl St 12, Tel Aviv",
    unitLabel: "Flat 2",
    tenantNames: ["Dana Levi", "Avi Cohen"],
  },
  {
    kind: "endingSoon",
    leaseId: 12,
    addressLabel: "Rothschild Blvd 40, Tel Aviv",
    unitLabel: "Studio",
    tenantNames: ["Noa Bar"],
    daysLeft: 17,
  },
  {
    kind: "draftToSign",
    leaseId: 13,
    addressLabel: "Ben Yehuda 7, Jerusalem",
    unitLabel: "Ground floor",
    tenantNames: ["Yoni Peretz"],
  },
];

function summary(overrides: Partial<OverviewSummaryDto> = {}): OverviewSummaryDto {
  return {
    monthlyRent: 123456,
    currency: "ILS",
    occupiedUnits: 3,
    totalUnits: 7,
    propertyCount: 2,
    tenantCount: 5,
    attention: ALL_KINDS,
    ...overrides,
  };
}

function renderOverview(answer: () => Promise<unknown>) {
  const call = vi.fn((command: string) =>
    command === "get_overview_summary" ? answer() : Promise.reject(new Error(command)),
  );
  const onOpen = vi.fn();
  render(<OverviewScreen call={call as unknown as Call} onOpen={onOpen} />);
  return { call, onOpen };
}

const kpi = (label: string) => screen.getByText(label).closest(".overview-kpi") as HTMLElement;
const attentionRow = (title: string) => screen.getByText(title).closest("li") as HTMLElement;
const barFill = () => screen.getByRole("progressbar").firstElementChild as HTMLElement;

test("the figures are shown exactly as the summary gives them", async () => {
  const { call } = renderOverview(() => Promise.resolve(summary()));
  await screen.findByText("Needs your attention");

  expect(within(kpi("Monthly rent")).getByText("1234.56 ILS")).not.toBeNull();
  expect(within(kpi("Occupancy")).getByText("3 / 7")).not.toBeNull();
  expect(within(kpi("Properties")).getByText("2")).not.toBeNull();
  expect(within(kpi("Properties")).getByText("7 units")).not.toBeNull();
  expect(within(kpi("Tenants")).getByText("5")).not.toBeNull();
  expect(parseFloat(barFill().style.width)).toBeCloseTo((3 / 7) * 100, 3);
  expect(call.mock.calls.map(([command]) => command)).toEqual(["get_overview_summary"]);
});

test("a single unit is counted in the singular", async () => {
  renderOverview(() => Promise.resolve(summary({ totalUnits: 1, occupiedUnits: 1 })));
  await screen.findByText("Needs your attention");
  expect(within(kpi("Properties")).getByText("1 unit")).not.toBeNull();
});

test("every kind of attention item shows its labels and wording", async () => {
  renderOverview(() => Promise.resolve(summary()));
  await screen.findByText("Needs your attention");

  expect(attentionRow("Address needs review").textContent).toContain("Old Mill Lane 9, Haifa");
  expect(attentionRow("Holdover — lease has ended").textContent).toContain(
    "Herzl St 12, Tel Aviv — Flat 2 · Dana Levi, Avi Cohen",
  );
  expect(attentionRow("Ends in 17 days").textContent).toContain(
    "Rothschild Blvd 40, Tel Aviv — Studio · Noa Bar",
  );
  expect(attentionRow("Draft waiting to be signed").textContent).toContain(
    "Ben Yehuda 7, Jerusalem — Ground floor · Yoni Peretz",
  );
  expect(attentionRow("Address needs review").className).toBe("overview-tone-warn");
  expect(attentionRow("Holdover — lease has ended").className).toBe("overview-tone-danger");
  expect(attentionRow("Draft waiting to be signed").className).toBe("overview-tone-info");
});

test("Ending soon titles are picked from the summary's day counts, including zero and one", async () => {
  const ending = (
    leaseId: number,
    daysLeft: number,
    notice?: { deadline: string; days: number },
  ): AttentionItemDto => ({
    kind: "endingSoon",
    leaseId,
    addressLabel: `Street ${leaseId}`,
    unitLabel: "A",
    tenantNames: ["Tal"],
    daysLeft,
    ...(notice && { noticeDeadline: notice.deadline, daysToNoticeDeadline: notice.days }),
  });
  const attention = [
    ending(1, 0),
    ending(2, 1),
    ending(3, 9),
    ending(4, 65, { deadline: "2027-05-15", days: 5 }),
    ending(5, 60, { deadline: "2027-05-10", days: 0 }),
    ending(6, 20, { deadline: "2027-04-01", days: -40 }),
    ending(7, 0, { deadline: "2027-03-01", days: -60 }),
    ending(8, 31, { deadline: "2027-05-11", days: 1 }),
  ];
  renderOverview(() => Promise.resolve(summary({ attention })));
  await screen.findByText("Needs your attention");

  expect(attentionRow("Ends today").textContent).toContain("Street 1 — A · Tal");
  expect(attentionRow("Ends in 1 day").textContent).toContain("Street 2 — A · Tal");
  expect(attentionRow("Ends in 9 days").textContent).toContain("Street 3 — A · Tal");
  expect(attentionRow("Notice Deadline in 5 days").textContent).toContain("Street 4 — A · Tal");
  expect(attentionRow("Notice Deadline today").textContent).toContain("Street 5 — A · Tal");
  expect(attentionRow("Notice Deadline passed — ends in 20 days").textContent).toContain(
    "Street 6 — A · Tal",
  );
  expect(attentionRow("Notice Deadline passed — ends today").textContent).toContain(
    "Street 7 — A · Tal",
  );
  expect(attentionRow("Notice Deadline in 1 day").textContent).toContain("Street 8 — A · Tal");
  expect(attentionRow("Notice Deadline in 5 days").className).toBe("overview-tone-warn");
  expect(screen.queryByText(/NaN|undefined|-\d/)).toBeNull();
});

test("Open names the record: the property for an address, the lease for every lease item, and changes nothing", async () => {
  const { call, onOpen } = renderOverview(() => Promise.resolve(summary()));
  await screen.findByText("Needs your attention");

  const expected: [string, OpenTarget][] = [
    ["Address needs review", { page: "Properties", propertyId: 4 }],
    ["Holdover — lease has ended", { page: "Leases", leaseId: 11 }],
    ["Ends in 17 days", { page: "Leases", leaseId: 12 }],
    ["Draft waiting to be signed", { page: "Leases", leaseId: 13 }],
  ];
  for (const [title, target] of expected) {
    onOpen.mockClear();
    fireEvent.click(within(attentionRow(title)).getByRole("button", { name: /Open/ }));
    expect(onOpen).toHaveBeenCalledExactlyOnceWith(target);
  }
  expect(call.mock.calls.map(([command]) => command)).toEqual(["get_overview_summary"]);
});

test("an empty attention list shows the empty state and no Open buttons", async () => {
  renderOverview(() => Promise.resolve(summary({ attention: [] })));
  expect(await screen.findByText("Nothing needs your attention right now.")).not.toBeNull();
  expect(screen.queryByRole("list")).toBeNull();
  expect(screen.queryByRole("button", { name: /Open/ })).toBeNull();
});

test("a vault with no units shows 0 / 0 and an empty bar", async () => {
  renderOverview(() =>
    Promise.resolve(
      summary({
        monthlyRent: 0,
        occupiedUnits: 0,
        totalUnits: 0,
        propertyCount: 0,
        tenantCount: 0,
        attention: [],
      }),
    ),
  );
  await screen.findByText("Needs your attention");

  expect(within(kpi("Occupancy")).getByText("0 / 0")).not.toBeNull();
  expect(barFill().style.width).toBe("0%");
  expect(within(kpi("Monthly rent")).getByText("0.00 ILS")).not.toBeNull();
  expect(screen.queryByText(/NaN|Infinity/)).toBeNull();
});

test("while the summary loads, neither figures nor the empty state are shown", () => {
  renderOverview(() => new Promise(() => {}));
  expect(screen.getByText("Loading…")).not.toBeNull();
  expect(screen.queryByText("Nothing needs your attention right now.")).toBeNull();
  expect(screen.queryByText("Monthly rent")).toBeNull();
});

test("a failed load shows the error instead of a blank page", async () => {
  renderOverview(() => Promise.reject({ kind: "Internal", message: "could not read the vault" }));
  expect((await screen.findByRole("alert")).textContent).toBe("could not read the vault");
  expect(screen.queryByText("Loading…")).toBeNull();
});
