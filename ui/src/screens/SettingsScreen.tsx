import { useState, type FormEvent } from "react";
import { errorMessage } from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { ExpenseCategoriesSection } from "./ExpenseCategoriesSection";

interface SettingsScreenProps {
  call: Call;
}

export function SettingsScreen({ call }: SettingsScreenProps) {
  return (
    <div className="settings-page">
      <PasswordSection call={call} />
      <ExpenseCategoriesSection call={call} />
    </div>
  );
}

function PasswordSection({ call }: SettingsScreenProps) {
  const [current, setCurrent] = useState("");
  const [password, setPassword] = useState("");
  const [repeated, setRepeated] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [saved, setSaved] = useState(false);
  const [busy, setBusy] = useState(false);

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    const typedCurrent = current;
    const typed = password;
    const typedAgain = repeated;
    setCurrent("");
    setPassword("");
    setRepeated("");
    setSaved(false);
    if (typed !== typedAgain) {
      setError("The two new passwords are not the same. Type the new password twice.");
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await call("change_password", { currentPassword: typedCurrent, newPassword: typed });
      setSaved(true);
    } catch (failure) {
      setError(errorMessage(failure));
    } finally {
      setBusy(false);
    }
  };

  return (
    <section className="card settings-section" aria-labelledby="password-title">
      <h2 id="password-title">Password</h2>
      <p className="form-lead">
        Change the password that opens Rentbook. Your records and your 24 recovery words stay the same.
        Exports made before the change still open with the password they were made with.
      </p>
      {busy && (
        <p className="settings-busy" role="status">
          Changing the password…
        </p>
      )}
      {error && (
        <p className="settings-error" role="alert">
          {error}
        </p>
      )}
      {saved && (
        <p className="form-note" role="status">
          The password is changed. Use the new one next time you unlock.
        </p>
      )}
      <form className="settings-form" onSubmit={submit}>
        <label className="form-field">
          Current password
          <input
            type="password"
            autoComplete="current-password"
            value={current}
            onChange={(event) => setCurrent(event.target.value)}
          />
        </label>
        <label className="form-field">
          New password
          <input
            type="password"
            autoComplete="new-password"
            value={password}
            onChange={(event) => setPassword(event.target.value)}
          />
        </label>
        <label className="form-field">
          Repeat new password
          <input
            type="password"
            autoComplete="new-password"
            value={repeated}
            onChange={(event) => setRepeated(event.target.value)}
          />
        </label>
        <button type="submit" className="btn-primary" disabled={busy}>
          {busy ? "Changing…" : "Change password"}
        </button>
      </form>
    </section>
  );
}
