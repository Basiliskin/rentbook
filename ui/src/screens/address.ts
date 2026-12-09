import type { AddressInput } from "../ipc/contract";

function joined(...parts: (string | null)[]): string {
  return parts
    .map((part) => part?.trim() ?? "")
    .filter((part) => part !== "")
    .join(" ");
}

export function formatAddress(address: AddressInput): string {
  return [
    joined(address.street, address.houseNumber),
    joined(address.postalCode, address.city),
    joined(address.country),
  ]
    .filter((part) => part !== "")
    .join(", ");
}
