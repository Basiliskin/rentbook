import { useEffect, useRef, useState } from "react";
import {
  errorKind,
  errorMessage,
  type ArrearsViewDto,
  type ErrorKind,
  type LeaseRowDto,
  type PropertyDto,
  type TenantDto,
} from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { tenantNames, unitName } from "./leaseDisplay";
import { formatMinor } from "./money";
import { WriteOffForm, type WriteOff } from "./WriteOffForm";

const REFUSALS: Partial<Record<ErrorKind, string>> = {
  LeaseNotEnded: "Debt can only be written off once the lease has ended.",
  MissingWriteOffReason: "Enter a reason for the write-off.",
  WriteOffExceedsOwed: "That is more than this lease still owes.",
  NoOpenCharge: "This lease has no unpaid charge to write off.",
};

function writeOffRefusal(failure: unknown): string {
  return REFUSALS[errorKind(failure)] ?? errorMessage(failure);
}

interface ArrearsScreenProps {
  call: Call;
}

interface Loaded {
  view: ArrearsViewDto;
  leases: LeaseRowDto[];
  properties: PropertyDto[];
  tenants: TenantDto[];
}

function leaseLabel(loaded: Loaded, leaseId: number): string {
  const lease = loaded.leases.find((row) => row.id === leaseId);
  if (!lease) return `Lease ${leaseId}`;
  return `${unitName(loaded.properties, lease.unitId)} · ${tenantNames(loaded.tenants, lease.tenantIds)}`;
}

function canWriteOff(loaded: Loaded, leaseId: number): boolean {
  const status = loaded.leases.find((row) => row.id === leaseId)?.displayStatus;
  return status === "Ended" || status === "Cancelled";
}

function overdueText(agingDays: number): string {
  return `${agingDays} ${agingDays === 1 ? "day" : "days"} overdue`;
}

export function ArrearsScreen({ call }: ArrearsScreenProps) {
  const [loaded, setLoaded] = useState<Loaded | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [writingOff, setWritingOff] = useState<number | null>(null);
  const [refusal, setRefusal] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const inFlight = useRef(false);

  useEffect(() => {
    let active = true;
    Promise.all([
      call("get_arrears"),
      call("list_leases"),
      call("list_properties"),
      call("list_tenants"),
    ]).then(
      ([view, leases, properties, tenants]) =>
        active && setLoaded({ view, leases, properties, tenants }),
      (failure) => active && setError(errorMessage(failure)),
    );
    return () => {
      active = false;
    };
  }, [call]);

  const openWriteOff = (leaseId: number) => {
    setRefusal(null);
    setWritingOff(leaseId);
  };

  const closeWriteOff = () => {
    setRefusal(null);
    setWritingOff(null);
  };

  const writeOff = async (typed: WriteOff) => {
    if (inFlight.current) return;
    inFlight.current = true;
    setBusy(true);
    setRefusal(null);
    try {
      await call("write_off_lease_debt", typed);
    } catch (failure) {
      setRefusal(writeOffRefusal(failure));
      return;
    } finally {
      inFlight.current = false;
      setBusy(false);
    }
    setWritingOff(null);
    try {
      const view = await call("get_arrears");
      setLoaded((current) => current && { ...current, view });
    } catch (failure) {
      setError(errorMessage(failure));
    }
  };

  return (
    <section className="arrears" aria-labelledby="arrears-title">
      <h2 id="arrears-title" className="arrears-title">
        Arrears
      </h2>
      {error && (
        <p className="arrears-error" role="alert">
          {error}
        </p>
      )}
      {loaded === null ? (
        !error && <p className="arrears-loading">Loading…</p>
      ) : (
        <>
          {loaded.view.arrears.length === 0 ? (
            <p className="arrears-none">Nothing is overdue</p>
          ) : (
            loaded.view.arrears.map((row) => {
              const label = leaseLabel(loaded, row.leaseId);
              return (
                <section key={row.leaseId} className="card flush arrears-lease" aria-label={label}>
                  <div className="arrears-lease-head">
                    <h3 className="arrears-lease-title">{label}</h3>
                    {canWriteOff(loaded, row.leaseId) && writingOff !== row.leaseId && (
                      <button
                        type="button"
                        className="btn-small ghost"
                        aria-label={`Write off debt for ${label}`}
                        onClick={() => openWriteOff(row.leaseId)}
                      >
                        Write off
                      </button>
                    )}
                  </div>
                  {writingOff === row.leaseId && (
                    <>
                      {refusal && (
                        <p className="arrears-error arrears-write-off-refusal" role="alert">
                          {refusal}
                        </p>
                      )}
                      <WriteOffForm
                        leaseId={row.leaseId}
                        label={label}
                        currency={loaded.view.currency}
                        busy={busy}
                        onRefusal={setRefusal}
                        onSubmit={writeOff}
                        onCancel={closeWriteOff}
                      />
                    </>
                  )}
                  <table className="table" aria-label={`Overdue charges for ${label}`}>
                    <thead>
                      <tr>
                        <th>Period</th>
                        <th className="num">Outstanding</th>
                        <th>Overdue</th>
                      </tr>
                    </thead>
                    <tbody>
                      {row.overdue.map((charge) => (
                        <tr key={charge.chargeId ?? `pending-${charge.period}`}>
                          <td>
                            {charge.period}
                            {charge.pending && (
                              <span className="arrears-pending-marker">Pending opening balance</span>
                            )}
                          </td>
                          <td className="num">{formatMinor(charge.outstanding, loaded.view.currency)}</td>
                          <td className="arrears-aging">{overdueText(charge.agingDays)}</td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </section>
              );
            })
          )}
          {loaded.view.inCredit.length > 0 && (
            <section className="card arrears-ahead" aria-labelledby="arrears-ahead-title">
              <h3 id="arrears-ahead-title">In credit</h3>
              <ul className="arrears-ahead-list">
                {loaded.view.inCredit.map((row) => (
                  <li key={row.leaseId} className="arrears-ahead-row">
                    <span>{leaseLabel(loaded, row.leaseId)}</span>
                    <span className="num">{formatMinor(row.credit, loaded.view.currency)}</span>
                  </li>
                ))}
              </ul>
            </section>
          )}
        </>
      )}
    </section>
  );
}
