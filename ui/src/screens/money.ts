export function formatMinor(minor: number, currency: string): string {
  const digits = String(minor < 0 ? -minor : minor).padStart(3, "0");
  const sign = minor < 0 ? "-" : "";
  return `${sign}${digits.slice(0, -2)}.${digits.slice(-2)} ${currency}`;
}
