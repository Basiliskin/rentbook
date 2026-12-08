export const ACTIVITY_INTERVAL_MS = 30_000;

const INPUT_EVENTS = ["keydown", "pointerdown", "wheel"] as const;

/** Reports real user input at most once per interval. Returns a function that stops listening. */
export function reportUserActivity(
  report: () => void,
  intervalMs: number = ACTIVITY_INTERVAL_MS,
): () => void {
  let lastReportedAt: number | null = null;
  const onInput = () => {
    const now = Date.now();
    if (lastReportedAt === null || now - lastReportedAt >= intervalMs) {
      lastReportedAt = now;
      report();
    }
  };
  for (const event of INPUT_EVENTS) {
    window.addEventListener(event, onInput, { capture: true, passive: true });
  }
  return () => {
    for (const event of INPUT_EVENTS) {
      window.removeEventListener(event, onInput, { capture: true });
    }
  };
}

/** Asks whether the vault is still open on every interval. Returns a function that stops asking. */
export function watchForAutoLock(
  check: () => void,
  intervalMs: number = ACTIVITY_INTERVAL_MS,
): () => void {
  const timer = window.setInterval(check, intervalMs);
  return () => window.clearInterval(timer);
}
