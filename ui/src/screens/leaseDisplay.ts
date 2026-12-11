import type { LeaseDisplayStatus, LeaseRowDto, PropertyDto, TenantDto } from "../ipc/contract";
import { formatAddress } from "./address";

export type UnitStatus = "Active" | "Holdover" | "Signed" | "Draft" | "Vacant";

export interface UnitStatusResult {
  status: UnitStatus;
  lease?: LeaseRowDto;
}

const PILL_PRECEDENCE = ["Active", "Signed", "Draft"] as const;

const CURRENT_STATUSES: ReadonlySet<LeaseDisplayStatus> = new Set(["Draft", "Signed", "Active"]);

export function unitName(properties: PropertyDto[], unitId: number): string {
  for (const property of properties) {
    const unit = property.units.find((candidate) => candidate.id === unitId);
    if (unit) {
      return `${formatAddress(property.address)} — ${unit.label}`;
    }
  }
  return `Unit ${unitId}`;
}

export function tenantNames(tenants: TenantDto[], tenantIds: number[]): string {
  return tenantIds
    .map((id) => tenants.find((tenant) => tenant.id === id)?.displayName ?? `Tenant ${id}`)
    .join(", ");
}

export function unitStatus(unitId: number, leases: LeaseRowDto[]): UnitStatusResult {
  for (const pill of PILL_PRECEDENCE) {
    const lease = leases.find((row) => row.unitId === unitId && row.displayStatus === pill);
    if (lease) {
      return { status: pill === "Active" && lease.isHoldover ? "Holdover" : pill, lease };
    }
  }
  return { status: "Vacant" };
}

export function currentLeaseCount(tenantId: number, leases: LeaseRowDto[]): number {
  return leases.filter(
    (lease) => lease.tenantIds.includes(tenantId) && CURRENT_STATUSES.has(lease.displayStatus),
  ).length;
}

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/** Formats an ISO day such as "2026-06-01" as "1 Jun 2026". */
export function formatDay(iso: string): string {
  const [year, month, day] = iso.split("-").map(Number);
  return `${day} ${MONTHS[month - 1]} ${year}`;
}

/** Says where today sits in a lease term: "starts 1 Jun 2026", "5 months left", "ends this month" or "term over". */
export function termRemaining(start: string, end: string, today: Date): string {
  const todayIso = `${today.getFullYear()}-${String(today.getMonth() + 1).padStart(2, "0")}-${String(today.getDate()).padStart(2, "0")}`;
  if (todayIso < start) return `starts ${formatDay(start)}`;
  if (todayIso > end) return "term over";
  const [endYear, endMonth] = end.split("-").map(Number);
  const months = (endYear - today.getFullYear()) * 12 + (endMonth - 1 - today.getMonth());
  if (months === 0) return "ends this month";
  return months === 1 ? "1 month left" : `${months} months left`;
}
