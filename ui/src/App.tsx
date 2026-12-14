import { useCallback, useEffect, useMemo, useState } from "react";
import { reportUserActivity, watchForAutoLock } from "./activity";
import { errorKind, errorMessage, type SessionStatus } from "./ipc/contract";
import { call, callRaw, type Call, type RawCall } from "./ipc/invoke";
import { RecoveryScreen, type RecoveryStep } from "./screens/RecoveryScreen";
import { SetupScreen } from "./screens/SetupScreen";
import { ShellScreen } from "./screens/ShellScreen";
import { UnlockScreen } from "./screens/UnlockScreen";

type View =
  | { name: "loading" }
  | { name: "setup" }
  | { name: "unlock" }
  | { name: "recovery"; step: RecoveryStep }
  | { name: "home" }
  | { name: "leftoverDatabase" }
  | { name: "failed"; message: string };

function viewFor(status: SessionStatus): View {
  switch (status) {
    case "needsSetup":
    case "pendingSetup":
      return { name: "setup" };
    case "locked":
      return { name: "unlock" };
    case "recovered":
      return { name: "recovery", step: "newPassword" };
    case "unlocked":
      return { name: "home" };
  }
}

function sameView(a: View, b: View): boolean {
  if (a.name === "recovery" && b.name === "recovery") {
    return a.step === b.step;
  }
  return a.name === b.name;
}

function vaultIsOpen(view: View): boolean {
  return view.name === "home" || (view.name === "recovery" && view.step === "newPassword");
}

interface Navigation {
  showHome: (activationWarning: string | null) => void;
  showUnlock: () => void;
  showRecoveryWords: () => void;
  showNewPassword: () => void;
}

function ignore() {}

export function App() {
  const [view, setView] = useState<View>({ name: "loading" });
  const [activationWarning, setActivationWarning] = useState<string | null>(null);

  const guardedCall = useCallback<Call>(async (command, ...args) => {
    try {
      return await call(command, ...args);
    } catch (failure) {
      if (errorKind(failure) === "Locked") {
        setView({ name: "unlock" });
      }
      throw failure;
    }
  }, []);

  const guardedCallRaw = useCallback<RawCall>(async (command, bytes, headers) => {
    try {
      return await callRaw(command, bytes, headers);
    } catch (failure) {
      if (errorKind(failure) === "Locked") {
        setView({ name: "unlock" });
      }
      throw failure;
    }
  }, []);

  useEffect(() => {
    let active = true;
    call("session_state").then(
      (status) => active && setView(viewFor(status)),
      (failure) =>
        active &&
        setView(
          errorKind(failure) === "LeftoverDatabase"
            ? { name: "leftoverDatabase" }
            : { name: "failed", message: errorMessage(failure) },
        ),
    );
    return () => {
      active = false;
    };
  }, []);

  const open = vaultIsOpen(view);
  useEffect(() => {
    if (!open) {
      return;
    }
    const stopReporting = reportUserActivity(() => {
      guardedCall("record_activity").catch(ignore);
    });
    const stopWatching = watchForAutoLock(() => {
      guardedCall("session_state").then((status) => {
        const next = viewFor(status);
        setView((current) => (sameView(current, next) ? current : next));
      }, ignore);
    });
    return () => {
      stopReporting();
      stopWatching();
    };
  }, [open, guardedCall]);

  const navigation = useMemo<Navigation>(
    () => ({
      showHome: (warning) => {
        setActivationWarning(warning);
        setView({ name: "home" });
      },
      showUnlock: () => setView({ name: "unlock" }),
      showRecoveryWords: () => setView({ name: "recovery", step: "words" }),
      showNewPassword: () => setView({ name: "recovery", step: "newPassword" }),
    }),
    [],
  );

  return (
    <main className={view.name === "home" || view.name === "unlock" ? "app" : "app app-padded"}>
      {renderView(view, activationWarning, guardedCall, guardedCallRaw, navigation)}
    </main>
  );
}

function renderView(
  view: View,
  activationWarning: string | null,
  guardedCall: Call,
  guardedCallRaw: RawCall,
  navigation: Navigation,
) {
  const { showHome, showUnlock, showRecoveryWords, showNewPassword } = navigation;
  switch (view.name) {
    case "loading":
      return null;
    case "setup":
      return (
        <SetupScreen call={guardedCall} onUnlocked={showHome} onImported={showUnlock} />
      );
    case "unlock":
      return (
        <UnlockScreen call={guardedCall} onUnlocked={showHome} onRecover={showRecoveryWords} />
      );
    case "recovery":
      return (
        <RecoveryScreen
          call={guardedCall}
          step={view.step}
          onRecovered={showNewPassword}
          onUnlocked={showHome}
          onLeave={showUnlock}
        />
      );
    case "home":
      return (
        <ShellScreen
          call={guardedCall}
          callRaw={guardedCallRaw}
          activationWarning={activationWarning}
          onLocked={showUnlock}
        />
      );
    case "leftoverDatabase":
      return (
        <section className="notice" role="alert">
          <h1>Unfinished setup found</h1>
          <p>
            The Rentbook profile folder holds a database left over from a setup that was
            interrupted, but no key file. Rentbook has not changed or deleted anything. Check the
            folder by hand before setting up again.
          </p>
        </section>
      );
    case "failed":
      return (
        <section className="notice" role="alert">
          <h1>Rentbook could not start</h1>
          <p>{view.message}</p>
        </section>
      );
  }
}
