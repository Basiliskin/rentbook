import { useRef, useState } from "react";
import { errorKind, errorMessage } from "../ipc/contract";
import type { Call, RawCall } from "../ipc/invoke";
import { ArrearsScreen } from "./ArrearsScreen";
import { BackupScreen, type BackupActions, type BackupFailure, type BackupTask, type ExportStatus } from "./BackupScreen";
import { DocumentsScreen } from "./DocumentsScreen";
import { ExpensesScreen } from "./ExpensesScreen";
import { LeasesScreen } from "./LeasesScreen";
import { OverviewScreen, type OpenTarget } from "./OverviewScreen";
import { PageHeader } from "./PageHeader";
import { PropertiesScreen } from "./PropertiesScreen";
import { restoreFailureMessage } from "./RestoreForm";
import { goBackFailureMessage } from "./SafetyCopyCard";
import type { SecretKind } from "./SecretFields";
import { SettingsScreen } from "./SettingsScreen";
import { Sidebar, type Page } from "./Sidebar";
import { TenantsScreen } from "./TenantsScreen";
import { VendorsScreen } from "./VendorsScreen";

const PAGE_ACTIONS: Partial<Record<Page, string>> = {
  Properties: "+ Add property",
  Tenants: "+ Add tenant",
  Leases: "+ Draft lease",
  Expenses: "+ Record expense",
  Vendors: "+ Add vendor",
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
  const [openTarget, setOpenTarget] = useState<OpenTarget | null>(null);
  const [exportStatus, setExportStatus] = useState<ExportStatus>({ kind: "idle" });
  const [backupTask, setBackupTask] = useState<BackupTask | null>(null);
  const [backupFailure, setBackupFailure] = useState<BackupFailure | null>(null);
  const [restoreFile, setRestoreFile] = useState<string | null>(null);
  const backupRunning = useRef(false);

  const navigate = (next: Page) => {
    setPage(next);
    setOpenRequest(0);
    setOpenTarget(null);
  };

  const openRecord = (target: OpenTarget) => {
    setPage(target.page);
    setOpenRequest(0);
    setOpenTarget(target);
  };

  const openLeaseId = openTarget?.page === "Leases" ? openTarget.leaseId : undefined;
  const openPropertyId = openTarget?.page === "Properties" ? openTarget.propertyId : undefined;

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

  const runBackupTask = async (
    task: BackupTask,
    work: () => Promise<void>,
    describeFailure?: (failure: unknown) => string,
  ): Promise<boolean> => {
    if (backupRunning.current) return false;
    backupRunning.current = true;
    setBackupTask(task);
    setBackupFailure(null);
    try {
      await work();
      return true;
    } catch (failure) {
      if (task !== "export" && describeFailure) {
        setBackupFailure({ task, message: describeFailure(failure) });
      }
      return false;
    } finally {
      backupRunning.current = false;
      setBackupTask(null);
    }
  };

  const exportVault = () => {
    void runBackupTask("export", async () => {
      setExportStatus({ kind: "idle" });
      try {
        const result = await call("export_vault");
        setExportStatus(result.kind === "cancelled" ? { kind: "idle" } : result);
      } catch (failure) {
        setExportStatus({ kind: "failed", message: errorMessage(failure) });
      }
    });
  };

  const restore = (kind: SecretKind, secret: string) => {
    void runBackupTask(
      "restore",
      async () => {
        if (kind === "password") {
          await call("restore_vault_with_password", { password: secret });
        } else {
          await call("restore_vault_with_words", { words: secret });
        }
        onLocked();
      },
      (failure) => restoreFailureMessage(kind, failure),
    );
  };

  const goBack = (kind: SecretKind, secret: string) => {
    void runBackupTask(
      "goBack",
      async () => {
        if (kind === "password") {
          await call("go_back_with_password", { password: secret });
        } else {
          await call("go_back_with_words", { words: secret });
        }
        onLocked();
      },
      (failure) => goBackFailureMessage(kind, failure),
    );
  };

  const deleteSafetyCopy = () =>
    runBackupTask("delete", () => call("delete_safety_copy"), errorMessage);

  const backupActions: BackupActions = {
    running: backupTask,
    exportStatus,
    failure: backupFailure,
    restoreFile,
    onRestoreFileChosen: setRestoreFile,
    onExport: exportVault,
    onRestore: restore,
    onGoBack: goBack,
    onDeleteSafetyCopy: deleteSafetyCopy,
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
        {page === "Overview" && <OverviewScreen call={call} onOpen={openRecord} />}
        {page === "Properties" && (
          <PropertiesScreen
            call={call}
            callRaw={callRaw}
            openRequest={openRequest}
            openPropertyId={openPropertyId}
          />
        )}
        {page === "Tenants" && <TenantsScreen call={call} callRaw={callRaw} openRequest={openRequest} />}
        {page === "Leases" && (
          <LeasesScreen call={call} callRaw={callRaw} openRequest={openRequest} openLeaseId={openLeaseId} />
        )}
        {page === "Arrears" && <ArrearsScreen call={call} />}
        {page === "Expenses" && <ExpensesScreen call={call} callRaw={callRaw} openRequest={openRequest} />}
        {page === "Vendors" && <VendorsScreen call={call} callRaw={callRaw} openRequest={openRequest} />}
        {page === "Documents" && <DocumentsScreen call={call} callRaw={callRaw} />}
        {page === "Backup" && <BackupScreen call={call} actions={backupActions} />}
        {page === "Settings" && <SettingsScreen call={call} />}
      </div>
    </div>
  );
}
