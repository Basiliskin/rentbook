import { useState } from "react";
import { errorKind, errorMessage } from "../ipc/contract";
import type { Call, RawCall } from "../ipc/invoke";
import { ArrearsScreen } from "./ArrearsScreen";
import { DocumentsScreen } from "./DocumentsScreen";
import { LeasesScreen } from "./LeasesScreen";
import { OverviewScreen } from "./OverviewScreen";
import { PageHeader } from "./PageHeader";
import { PropertiesScreen } from "./PropertiesScreen";
import { Sidebar, type Page } from "./Sidebar";
import { TenantsScreen } from "./TenantsScreen";

const PAGE_ACTIONS: Partial<Record<Page, string>> = {
  Properties: "+ Add property",
  Tenants: "+ Add tenant",
  Leases: "+ Draft lease",
};

interface ShellScreenProps {
  call: Call;
  callRaw: RawCall;
  activationWarning: string | null;
  onLocked: () => void;
}

export function ShellScreen({ call, callRaw, activationWarning, onLocked }: ShellScreenProps) {
  const [page, setPage] = useState<Page>("Overview");
  const [error, setError] = useState<string | null>(null);
  const [openRequest, setOpenRequest] = useState(0);

  const navigate = (next: Page) => {
    setPage(next);
    setOpenRequest(0);
  };

  const actionLabel = PAGE_ACTIONS[page];
  const action = actionLabel
    ? { label: actionLabel, onClick: () => setOpenRequest((count) => count + 1) }
    : undefined;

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
      <Sidebar page={page} onNavigate={navigate} onLock={lock} />
      <div className="shell-main">
        <PageHeader title={page} action={action} />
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
        {page === "Overview" && <OverviewScreen call={call} onNavigate={navigate} />}
        {page === "Properties" && <PropertiesScreen call={call} callRaw={callRaw} openRequest={openRequest} />}
        {page === "Tenants" && <TenantsScreen call={call} callRaw={callRaw} openRequest={openRequest} />}
        {page === "Leases" && <LeasesScreen call={call} callRaw={callRaw} openRequest={openRequest} />}
        {page === "Arrears" && <ArrearsScreen call={call} />}
        {page === "Documents" && <DocumentsScreen call={call} callRaw={callRaw} />}
      </div>
    </div>
  );
}
