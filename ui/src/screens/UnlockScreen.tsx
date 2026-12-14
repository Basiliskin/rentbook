import { useState, type FormEvent, type KeyboardEvent } from "react";
import { errorKind, errorMessage } from "../ipc/contract";
import type { Call } from "../ipc/invoke";

interface UnlockScreenProps {
  call: Call;
  onUnlocked: (activationWarning: string | null) => void;
  onRecover: () => void;
}

export function UnlockScreen({ call, onUnlocked, onRecover }: UnlockScreenProps) {
  const [password, setPassword] = useState("");
  const [shown, setShown] = useState(false);
  const [capsLock, setCapsLock] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const trackCapsLock = (event: KeyboardEvent<HTMLInputElement>) =>
    setCapsLock(event.getModifierState("CapsLock"));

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
    <div className="unlock">
      <aside className="unlock-brand">
        <div className="shell-brand">
          <span className="shell-logo">R</span>Rentbook
        </div>
        <div>
          <h2>Your rentals, your Mac.</h2>
          <ul>
            <li>Leases, rent and arrears in one book</li>
            <li>Documents kept next to the records they belong to</li>
            <li>Encrypted vault — nothing leaves this computer</li>
          </ul>
        </div>
        <small>Locked after 15 min idle</small>
      </aside>
      <section className="unlock-main" aria-labelledby="unlock-title">
        <form className="unlock-form" onSubmit={submit}>
          <h1 id="unlock-title">Unlock</h1>
          <div className="form-field">
            <label htmlFor="unlock-password">Password</label>
            <span className="unlock-password">
              <input
                id="unlock-password"
                type={shown ? "text" : "password"}
                autoComplete="current-password"
                autoFocus
                value={password}
                onChange={(event) => setPassword(event.target.value)}
                onKeyDown={trackCapsLock}
                onKeyUp={trackCapsLock}
              />
              <button
                type="button"
                className="unlock-reveal"
                aria-label={shown ? "Hide password" : "Show password"}
                onClick={() => setShown((current) => !current)}
              >
                {shown ? "Hide" : "Show"}
              </button>
            </span>
          </div>
          {capsLock && <p className="unlock-hint">⇪ Caps Lock is on</p>}
          {error && (
            <p className="unlock-error" role="alert">
              {error}
            </p>
          )}
          <button type="submit" className="btn-primary unlock-wide" disabled={busy || !password}>
            {busy ? "Unlocking…" : "Unlock"}
          </button>
          <hr />
          <button
            type="button"
            className="btn-secondary unlock-wide"
            onClick={onRecover}
            disabled={busy}
          >
            Use recovery words instead
          </button>
        </form>
      </section>
    </div>
  );
}
