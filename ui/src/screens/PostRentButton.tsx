import { useRef, useState } from "react";
import { errorMessage } from "../ipc/contract";
import type { Call } from "../ipc/invoke";

type Outcome = { posted: number } | { refusal: string };

export function PostRentButton({ call }: { call: Call }) {
  const [busy, setBusy] = useState(false);
  const [outcome, setOutcome] = useState<Outcome | null>(null);
  const running = useRef(false);

  const post = async () => {
    if (running.current) return;
    running.current = true;
    setBusy(true);
    setOutcome(null);
    try {
      const { posted } = await call("post_due_rent");
      setOutcome({ posted });
    } catch (failure) {
      setOutcome({ refusal: errorMessage(failure) });
    } finally {
      running.current = false;
      setBusy(false);
    }
  };

  return (
    <div className="post-rent">
      <button type="button" className="btn-secondary" disabled={busy} onClick={post}>
        Post rent
      </button>
      {outcome && "posted" in outcome && (
        <p className="post-rent-result" role="status">
          Posted {outcome.posted} rent {outcome.posted === 1 ? "charge" : "charges"}
        </p>
      )}
      {outcome && "refusal" in outcome && (
        <p className="leases-error" role="alert">
          {outcome.refusal}
        </p>
      )}
    </div>
  );
}
