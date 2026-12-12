import { useState, type FormEvent } from "react";
import {
  SUPPORTED_CURRENCIES,
  errorKind,
  errorMessage,
  type Currency,
} from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { ImportForm } from "./ImportForm";

interface SetupScreenProps {
  call: Call;
  onUnlocked: (activationWarning: string | null) => void;
  onImported: () => void;
}

type Step =
  | { name: "password" }
  | { name: "import" }
  | { name: "words"; words: string[] }
  | { name: "typeBack" };

export function SetupScreen({ call, onUnlocked, onImported }: SetupScreenProps) {
  const [step, setStep] = useState<Step>({ name: "password" });
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const goTo = (next: Step) => {
    setError(null);
    setStep(next);
  };

  const begin = async (currency: Currency, password: string) => {
    setBusy(true);
    setError(null);
    try {
      const words = await call("begin_setup", { currency, password });
      goTo({ name: "words", words });
    } catch (failure) {
      setError(errorMessage(failure));
    } finally {
      setBusy(false);
    }
  };

  const confirm = async (typedWords: string) => {
    setBusy(true);
    setError(null);
    try {
      const { activationWarning } = await call("confirm_setup", { typedWords });
      onUnlocked(activationWarning);
    } catch (failure) {
      setError(
        errorKind(failure) === "NotConfirmed"
          ? "Those words do not match the 24 recovery words. Check each word and its order, then try again."
          : errorMessage(failure),
      );
      setBusy(false);
    }
  };

  if (step.name === "import") {
    return (
      <ImportForm call={call} onImported={onImported} onBack={() => goTo({ name: "password" })} />
    );
  }

  return (
    <section className="setup" aria-labelledby="setup-title">
      <h1 id="setup-title">Set up Rentbook</h1>
      {step.name === "password" && (
        <PasswordStep busy={busy} onSubmit={begin} onMismatch={setError} />
      )}
      {step.name === "words" && (
        <WordsStep words={step.words} onDone={() => goTo({ name: "typeBack" })} />
      )}
      {step.name === "typeBack" && <TypeBackStep busy={busy} onSubmit={confirm} />}
      {error && (
        <p className="setup-error" role="alert">
          {error}
        </p>
      )}
      {step.name === "password" && (
        <div className="setup-import-offer">
          <p>Moving from another computer, or starting again from a Rentbook export file?</p>
          <button
            type="button"
            className="link-button"
            onClick={() => goTo({ name: "import" })}
            disabled={busy}
          >
            Import an export file
          </button>
        </div>
      )}
    </section>
  );
}

interface PasswordStepProps {
  busy: boolean;
  onSubmit: (currency: Currency, password: string) => void;
  onMismatch: (message: string) => void;
}

function PasswordStep({ busy, onSubmit, onMismatch }: PasswordStepProps) {
  const [currency, setCurrency] = useState<Currency>(SUPPORTED_CURRENCIES[0]);
  const [password, setPassword] = useState("");
  const [repeated, setRepeated] = useState("");

  const submit = (event: FormEvent) => {
    event.preventDefault();
    const matches = password === repeated;
    setPassword("");
    setRepeated("");
    if (!matches) {
      onMismatch("The two passwords are different. Type the same password in both fields.");
      return;
    }
    onSubmit(currency, password);
  };

  return (
    <form className="setup-form" onSubmit={submit}>
      <label>
        Currency
        <select
          value={currency}
          onChange={(event) => setCurrency(event.target.value as Currency)}
        >
          {SUPPORTED_CURRENCIES.map((code) => (
            <option key={code} value={code}>
              {code}
            </option>
          ))}
        </select>
      </label>
      <label>
        Password
        <input
          type="password"
          autoComplete="new-password"
          value={password}
          onChange={(event) => setPassword(event.target.value)}
        />
      </label>
      <label>
        Password again
        <input
          type="password"
          autoComplete="new-password"
          value={repeated}
          onChange={(event) => setRepeated(event.target.value)}
        />
      </label>
      <button type="submit" disabled={busy}>
        {busy ? "Creating…" : "Create vault"}
      </button>
    </form>
  );
}

function WordsStep({ words, onDone }: { words: string[]; onDone: () => void }) {
  return (
    <div className="setup-words">
      <p>
        These 24 recovery words are the only way back in if you forget your password. Write them
        down on paper, in order. They will not be shown again.
      </p>
      <ol className="setup-word-list" aria-label="Recovery words">
        {words.map((word, index) => (
          <li key={index}>{word}</li>
        ))}
      </ol>
      <button type="button" onClick={onDone}>
        I have written them down
      </button>
    </div>
  );
}

function TypeBackStep({
  busy,
  onSubmit,
}: {
  busy: boolean;
  onSubmit: (typedWords: string) => void;
}) {
  const [typed, setTyped] = useState("");

  const submit = (event: FormEvent) => {
    event.preventDefault();
    const words = typed;
    setTyped("");
    onSubmit(words);
  };

  return (
    <form className="setup-form" onSubmit={submit}>
      <label>
        Type all 24 recovery words, in order, separated by spaces
        <textarea
          rows={4}
          autoComplete="off"
          autoCorrect="off"
          autoCapitalize="off"
          spellCheck={false}
          value={typed}
          onChange={(event) => setTyped(event.target.value)}
        />
      </label>
      <button type="submit" disabled={busy}>
        {busy ? "Checking…" : "Finish setup"}
      </button>
    </form>
  );
}
