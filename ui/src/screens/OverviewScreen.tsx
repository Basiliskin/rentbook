import { useEffect, useState, type ReactNode } from "react";
import { errorMessage, type AttentionItemDto, type OverviewSummaryDto } from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { formatMinor } from "./money";

export type OpenTarget = { page: "Leases"; leaseId: number } | { page: "Properties"; propertyId: number };

interface OverviewScreenProps {
  call: Call;
  onOpen: (target: OpenTarget) => void;
}

type Tone = "warn" | "danger" | "info";

interface AttentionView {
  key: string;
  tone: Tone;
  title: string;
  detail: string;
  target: OpenTarget;
}

function plural(count: number, one: string, many: string): string {
  return `${count} ${count === 1 ? one : many}`;
}

function inDays(days: number): string {
  return days === 0 ? "today" : `in ${plural(days, "day", "days")}`;
}

function endingTitle(daysLeft: number, daysToNoticeDeadline: number | undefined): string {
  if (daysToNoticeDeadline === undefined) return `Ends ${inDays(daysLeft)}`;
  if (daysToNoticeDeadline >= 0) return `Notice Deadline ${inDays(daysToNoticeDeadline)}`;
  return `Notice Deadline passed — ends ${inDays(daysLeft)}`;
}

function attentionView(item: AttentionItemDto): AttentionView {
  const tenants = item.tenantNames.join(", ");
  if (item.kind === "addressNeedsReview") {
    return {
      key: `property-${item.propertyId}`,
      tone: "warn",
      title: "Address needs review",
      detail: [item.addressLabel, tenants].filter(Boolean).join(" · "),
      target: { page: "Properties", propertyId: item.propertyId },
    };
  }
  const where = `${item.addressLabel} — ${item.unitLabel}`;
  const detail = [where, tenants].filter(Boolean).join(" · ");
  const key = `${item.kind}-${item.leaseId}`;
  const target: OpenTarget = { page: "Leases", leaseId: item.leaseId };
  switch (item.kind) {
    case "holdover":
      return { key, tone: "danger", title: "Holdover — lease has ended", detail, target };
    case "draftToSign":
      return { key, tone: "info", title: "Draft waiting to be signed", detail, target };
    case "endingSoon":
      return { key, tone: "warn", title: endingTitle(item.daysLeft, item.daysToNoticeDeadline), detail, target };
  }
}

interface KpiProps {
  label: string;
  value: string;
  hint: string;
  children?: ReactNode;
}

function Kpi({ label, value, hint, children }: KpiProps) {
  return (
    <div className="overview-card overview-kpi">
      <span className="overview-muted">{label}</span>
      <strong>{value}</strong>
      {children}
      <small className="overview-muted">{hint}</small>
    </div>
  );
}

function OccupancyBar({ occupied, total }: { occupied: number; total: number }) {
  const ratio = total === 0 ? 0 : occupied / total;
  return (
    <span
      className="overview-bar"
      role="progressbar"
      aria-label="Units let"
      aria-valuemin={0}
      aria-valuemax={total}
      aria-valuenow={occupied}
    >
      <span style={{ width: `${ratio * 100}%` }} />
    </span>
  );
}

export function OverviewScreen({ call, onOpen }: OverviewScreenProps) {
  const [summary, setSummary] = useState<OverviewSummaryDto | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let active = true;
    call("get_overview_summary").then(
      (loaded) => active && setSummary(loaded),
      (failure) => active && setError(errorMessage(failure)),
    );
    return () => {
      active = false;
    };
  }, [call]);

  if (error) {
    return (
      <p className="overview-error" role="alert">
        {error}
      </p>
    );
  }
  if (summary === null) {
    return <p>Loading…</p>;
  }

  const items = summary.attention.map(attentionView);
  return (
    <>
      <section className="overview-kpis" aria-label="Key figures">
        <Kpi
          label="Monthly rent"
          value={formatMinor(summary.monthlyRent, summary.currency)}
          hint="from active leases"
        />
        <Kpi
          label="Occupancy"
          value={`${summary.occupiedUnits} / ${summary.totalUnits}`}
          hint="units let"
        >
          <OccupancyBar occupied={summary.occupiedUnits} total={summary.totalUnits} />
        </Kpi>
        <Kpi
          label="Properties"
          value={String(summary.propertyCount)}
          hint={plural(summary.totalUnits, "unit", "units")}
        />
        <Kpi label="Tenants" value={String(summary.tenantCount)} hint="on record" />
      </section>
      <section className="overview-card" aria-labelledby="attention-title">
        <h2 id="attention-title">Needs your attention</h2>
        {items.length === 0 ? (
          <p className="overview-empty">Nothing needs your attention right now.</p>
        ) : (
          <ul className="overview-attention">
            {items.map((item) => (
              <li key={item.key} className={`overview-tone-${item.tone}`}>
                <strong>{item.title}</strong>
                <span>{item.detail}</span>
                <button type="button" onClick={() => onOpen(item.target)}>
                  Open →
                </button>
              </li>
            ))}
          </ul>
        )}
      </section>
    </>
  );
}
