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
