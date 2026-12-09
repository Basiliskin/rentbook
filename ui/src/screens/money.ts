export function formatMinor(minor: number, currency: string): string {
  const sign = minor < 0 ? "-" : "";
  return `${sign}${minorToInput(minor < 0 ? -minor : minor)} ${currency}`;
}

/** Renders non-negative minor units as a plain editable amount such as "4500.50"; toMinorUnits reads it back. */
export function minorToInput(minor: number): string {
  const digits = String(minor).padStart(3, "0");
  return `${digits.slice(0, -2)}.${digits.slice(-2)}`;
}

/** Turns a typed amount such as "4500.50" into integer minor units, or null when it is not one. */
export function toMinorUnits(text: string): number | null {
  const match = /^(\d+)(?:\.(\d{1,2}))?$/.exec(text.trim());
  if (!match) {
    return null;
  }
  const minor = Number(match[1] + (match[2] ?? "").padEnd(2, "0"));
  return Number.isSafeInteger(minor) ? minor : null;
}
