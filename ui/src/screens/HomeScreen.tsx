import { useState } from "react";
import { errorKind, errorMessage } from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { LeasesScreen } from "./LeasesScreen";
import { PropertiesScreen } from "./PropertiesScreen";
import { TenantsScreen } from "./TenantsScreen";

const SECTIONS = ["Properties", "Tenants", "Leases"] as const;
type Section = (typeof SECTIONS)[number];

interface HomeScreenProps {
  call: Call;
  activationWarning: string | null;
  onLocked: () => void;
}

export function HomeScreen({ call, activationWarning, onLocked }: HomeScreenProps) {
  const [error, setError] = useState<string | null>(null);
  const [section, setSection] = useState<Section>("Properties");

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
      {activationWarning && (
        <p className="home-warning" role="alert">
          {activationWarning}
        </p>
      )}
      <div className="home-bar">
        <nav aria-label="Sections" className="home-nav">
          {SECTIONS.map((name) => (
            <button
              key={name}
              type="button"
              aria-current={section === name ? "page" : undefined}
              onClick={() => setSection(name)}
            >
              {name}
            </button>
          ))}
        </nav>
        <button type="button" onClick={lock}>
          Lock
        </button>
      </div>
      {error && (
        <p className="home-error" role="alert">
          {error}
        </p>
      )}
      {section === "Properties" && <PropertiesScreen call={call} />}
      {section === "Tenants" && <TenantsScreen call={call} />}
      {section === "Leases" && <LeasesScreen call={call} />}
    </section>
  );
}
