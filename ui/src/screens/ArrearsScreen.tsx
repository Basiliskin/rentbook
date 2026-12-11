import { useEffect, useState } from "react";
import {
  errorMessage,
  type ArrearsViewDto,
  type LeaseRowDto,
  type PropertyDto,
  type TenantDto,
} from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { tenantNames, unitName } from "./leaseDisplay";
import { formatMinor } from "./money";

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

function overdueText(agingDays: number): string {
  return `${agingDays} ${agingDays === 1 ? "day" : "days"} overdue`;
}

export function ArrearsScreen({ call }: ArrearsScreenProps) {
  const [loaded, setLoaded] = useState<Loaded | null>(null);
  const [error, setError] = useState<string | null>(null);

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
                  <h3 className="arrears-lease-title">{label}</h3>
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
