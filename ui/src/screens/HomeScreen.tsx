import { useState } from "react";
import { errorKind, errorMessage } from "../ipc/contract";
import type { Call } from "../ipc/invoke";

interface HomeScreenProps {
  call: Call;
  onLocked: () => void;
}

export function HomeScreen({ call, onLocked }: HomeScreenProps) {
  const [error, setError] = useState<string | null>(null);

  const lock = async () => {
    try {
      await call("lock");
      onLocked();
    } catch (failure) {
      if (errorKind(failure) === "Locked") {
        onLocked();
        return;
      }
      setError(errorMessage(failure));
    }
  };

  return (
    <section className="home" aria-labelledby="home-title">
      <h1 id="home-title">Vault unlocked</h1>
      <button type="button" onClick={lock}>
        Lock
      </button>
      {error && (
        <p className="home-error" role="alert">
          {error}
        </p>
      )}
    </section>
  );
}
