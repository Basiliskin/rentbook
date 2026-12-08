import { useState, type FormEvent } from "react";
import { errorKind, errorMessage } from "../ipc/contract";
import type { Call } from "../ipc/invoke";

export type RecoveryStep = "words" | "newPassword";

interface RecoveryScreenProps {
  call: Call;
  step: RecoveryStep;
  onRecovered: () => void;
  onUnlocked: (activationWarning: string | null) => void;
  onLeave: () => void;
}

export function RecoveryScreen({ call, step, onRecovered, onUnlocked, onLeave }: RecoveryScreenProps) {
  return step === "words" ? (
    <WordsStep call={call} onRecovered={onRecovered} onBack={onLeave} />
  ) : (
    <NewPasswordStep call={call} onUnlocked={onUnlocked} onLeft={onLeave} />
  );
}

function numberIn(message: string): string | undefined {
  return message.match(/\d+/g)?.at(-1);
}

function recoveryWordsMessage(failure: unknown): string {
  const message = errorMessage(failure);
  switch (errorKind(failure)) {
    case "WrongRecoveryKey":
      return "These are real recovery words, but they do not open this Rentbook. Check that they are the words you saved for it.";
    case "WrongWordCount": {
      const count = numberIn(message);
      return `The recovery key is exactly 24 words${count ? `; you typed ${count}` : ""}. Type all 24, in order, separated by spaces.`;
    }
    case "UnknownRecoveryWord": {
      const position = numberIn(message);
      return position
        ? `Word ${position} is not a recovery word. Check its spelling against your saved copy.`
        : "One of the words is not a recovery word. Check the spelling against your saved copy.";
    }
    case "BadRecoveryChecksum":
      return "Every word is a real recovery word, but together they do not form a valid key. Check for a misspelled or swapped word.";
    default:
      return message;
  }
}

interface WordsStepProps {
  call: Call;
  onRecovered: () => void;
  onBack: () => void;
}

function WordsStep({ call, onRecovered, onBack }: WordsStepProps) {
  const [words, setWords] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    const typed = words;
    setWords("");
    setBusy(true);
    setError(null);
    try {
      await call("recover_with_words", { words: typed });
      onRecovered();
    } catch (failure) {
      setError(recoveryWordsMessage(failure));
      setBusy(false);
    }
  };

  return (
    <section className="recovery" aria-labelledby="recovery-title">
      <h1 id="recovery-title">Open with recovery words</h1>
      <p>
        Type the 24 recovery words you saved when you set up Rentbook. You will then choose a new
        password.
      </p>
      <form className="recovery-form" onSubmit={submit}>
        <label>
          Recovery words, in order, separated by spaces
          <textarea
            rows={4}
            autoComplete="off"
            autoCorrect="off"
            autoCapitalize="off"
            spellCheck={false}
            autoFocus
            value={words}
            onChange={(event) => setWords(event.target.value)}
          />
        </label>
        <button type="submit" disabled={busy}>
          {busy ? "Checking…" : "Open with recovery words"}
        </button>
      </form>
      {error && (
        <p className="recovery-error" role="alert">
          {error}
        </p>
      )}
      <button type="button" className="link-button" onClick={onBack} disabled={busy}>
        Back to unlock
      </button>
    </section>
  );
}

interface NewPasswordStepProps {
  call: Call;
  onUnlocked: (activationWarning: string | null) => void;
  onLeft: () => void;
}

function NewPasswordStep({ call, onUnlocked, onLeft }: NewPasswordStepProps) {
  const [password, setPassword] = useState("");
  const [repeated, setRepeated] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    const typed = password;
    const typedAgain = repeated;
    setPassword("");
    setRepeated("");
    if (typed === "") {
      setError("Type a new password.");
      return;
    }
    if (typed !== typedAgain) {
      setError("The two passwords are not the same. Type the new password twice.");
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const { activationWarning } = await call("set_new_password", { newPassword: typed });
      onUnlocked(activationWarning);
    } catch (failure) {
      setError(errorMessage(failure));
      setBusy(false);
    }
  };

  const leave = async () => {
    setPassword("");
    setRepeated("");
    setBusy(true);
    try {
      await call("lock");
    } catch (failure) {
      if (errorKind(failure) !== "Locked") {
        setError(errorMessage(failure));
        setBusy(false);
        return;
      }
    }
    onLeft();
  };

  return (
    <section className="recovery" aria-labelledby="new-password-title">
      <h1 id="new-password-title">Choose a new password</h1>
      <p>
        The recovery words opened Rentbook. Choose a new password to finish; your old password
        stops working once it is saved. Your recovery words stay the same.
      </p>
      <form className="recovery-form" onSubmit={submit}>
        <label>
          New password
          <input
            type="password"
            autoComplete="new-password"
            autoFocus
            value={password}
            onChange={(event) => setPassword(event.target.value)}
          />
        </label>
        <label>
          Repeat new password
          <input
            type="password"
            autoComplete="new-password"
            value={repeated}
            onChange={(event) => setRepeated(event.target.value)}
          />
        </label>
        <button type="submit" disabled={busy}>
          {busy ? "Saving…" : "Save new password"}
        </button>
      </form>
      {error && (
        <p className="recovery-error" role="alert">
          {error}
        </p>
      )}
      <button type="button" className="link-button" onClick={leave} disabled={busy}>
        Back to unlock
      </button>
    </section>
  );
}
