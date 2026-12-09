import { useState } from "react";
import { errorKind, errorMessage } from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { LeasesScreen } from "./LeasesScreen";
import { OverviewScreen } from "./OverviewScreen";
import { PageHeader } from "./PageHeader";
import { PropertiesScreen } from "./PropertiesScreen";
import { Sidebar, type Page } from "./Sidebar";
import { TenantsScreen } from "./TenantsScreen";

interface ShellScreenProps {
  call: Call;
  activationWarning: string | null;
  onLocked: () => void;
}

export function ShellScreen({ call, activationWarning, onLocked }: ShellScreenProps) {
  const [page, setPage] = useState<Page>("Overview");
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
    <div className="shell">
      <Sidebar page={page} onNavigate={setPage} onLock={lock} />
      <div className="shell-main">
        <PageHeader title={page} />
        {activationWarning && (
          <p className="shell-warning" role="alert">
            {activationWarning}
          </p>
        )}
        {error && (
          <p className="shell-error" role="alert">
            {error}
          </p>
        )}
        {page === "Overview" && <OverviewScreen call={call} onNavigate={setPage} />}
        {page === "Properties" && <PropertiesScreen call={call} />}
        {page === "Tenants" && <TenantsScreen call={call} />}
        {page === "Leases" && <LeasesScreen call={call} />}
      </div>
    </div>
  );
}
