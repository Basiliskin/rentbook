import { useState, type FormEvent } from "react";
import { errorKind, errorMessage } from "../ipc/contract";
import type { Call } from "../ipc/invoke";

interface UnlockScreenProps {
  call: Call;
  onUnlocked: (activationWarning: string | null) => void;
  onRecover: () => void;
}

export function UnlockScreen({ call, onUnlocked, onRecover }: UnlockScreenProps) {
  const [password, setPassword] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    const typed = password;
    setPassword("");
    setBusy(true);
    setError(null);
    try {
      const { activationWarning } = await call("unlock_with_password", { password: typed });
      onUnlocked(activationWarning);
    } catch (failure) {
      setError(
        errorKind(failure) === "WrongPassword"
          ? "That password is not correct. Nothing was changed; try again."
          : errorMessage(failure),
      );
      setBusy(false);
    }
  };

  return (
    <section className="unlock" aria-labelledby="unlock-title">
      <h1 id="unlock-title">Unlock Rentbook</h1>
      <form className="unlock-form" onSubmit={submit}>
        <label>
          Password
          <input
            type="password"
            autoComplete="current-password"
            autoFocus
            value={password}
            onChange={(event) => setPassword(event.target.value)}
          />
        </label>
        <button type="submit" disabled={busy}>
          {busy ? "Unlocking…" : "Unlock"}
        </button>
      </form>
      {error && (
        <p className="unlock-error" role="alert">
          {error}
        </p>
      )}
      <button type="button" className="link-button" onClick={onRecover} disabled={busy}>
        Use recovery words
      </button>
    </section>
  );
}
