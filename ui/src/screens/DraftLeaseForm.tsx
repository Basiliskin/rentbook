import { useId, useState, type FormEvent, type ReactNode } from "react";
import type { DraftLeaseTerms, PropertyDto, TenantDto } from "../ipc/contract";
import { formatAddress } from "./address";
import { formatDay } from "./leaseDisplay";
import { toMinorUnits } from "./money";
import { NOTICE_DAYS_HINT, parseNoticeDays } from "./SetNoticePeriodForm";
import { TenantPicker } from "./TenantPicker";
import { ALL_SQUARE, OPENING_BALANCE_HINT, openingBalanceMinor, OpeningBalanceFields } from "./TrackingStartForm";

interface DraftLeaseFormProps {
  properties: PropertyDto[];
  tenants: TenantDto[];
  /** The installation currency, shown next to amounts when known. */
  currency?: string;
  /** Today as ISO `YYYY-MM-DD`; a lease starting before it is asked where things stood. */
  today?: string;
  busy: boolean;
  onInvalid: (message: string) => void;
  onSubmit: (terms: DraftLeaseTerms) => void;
  onCancel: () => void;
}

type RecordsFrom = "thisMonth" | "leaseStart";

const pad = (n: number) => String(n).padStart(2, "0");

export function localToday(): string {
  const now = new Date();
  return `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`;
}

/** The day before the same date `months` later: a 12-month lease from 1 Jun 2026 ends 31 May 2027. */
export function termEnd(start: string, months: number): string {
  const [year, month, day] = start.split("-").map(Number);
  const end = new Date(year, month - 1 + months, day - 1);
  return `${end.getFullYear()}-${pad(end.getMonth() + 1)}-${pad(end.getDate())}`;
}

const TERMS: [number, string][] = [
  [6, "6 months"],
  [12, "1 year"],
  [24, "2 years"],
];

export function DraftLeaseForm({
  properties,
  tenants,
  currency,
  today = localToday(),
  busy,
  onInvalid,
  onSubmit,
  onCancel,
}: DraftLeaseFormProps) {
  const [unitId, setUnitId] = useState("");
  const [tenantIds, setTenantIds] = useState<number[]>([]);
  const [start, setStart] = useState("");
  const [end, setEnd] = useState("");
  const [endChosen, setEndChosen] = useState(false);
  const [rent, setRent] = useState("");
  const [dueDay, setDueDay] = useState("1");
  const [dueDayChosen, setDueDayChosen] = useState(false);
  const [deposit, setDeposit] = useState("");
  const [notice, setNotice] = useState("");
  const [recordsFrom, setRecordsFrom] = useState<RecordsFrom>("thisMonth");
  const [balance, setBalance] = useState(ALL_SQUARE);
  const recordsName = useId();

  const startedAlready = start !== "" && start < today;
  const firstOfThisMonth = `${today.slice(0, 8)}01`;
  const thisMonthStart = start > firstOfThisMonth ? start : firstOfThisMonth;
  const trackingStart = recordsFrom === "leaseStart" ? start : thisMonthStart;
  const rentMinor = toMinorUnits(rent);

  const chooseStart = (value: string) => {
    setStart(value);
    if (!value) return;
    if (!endChosen) setEnd(termEnd(value, 12));
    if (!dueDayChosen) setDueDay(String(Math.min(28, Number(value.slice(8)))));
  };

  const submit = (event: FormEvent) => {
    event.preventDefault();
    const depositMinor = deposit.trim() === "" ? 0 : toMinorUnits(deposit);
    const noticeDays = parseNoticeDays(notice);
    if (unitId === "" || tenantIds.length === 0) {
      onInvalid("Choose a unit and at least one tenant.");
      return;
    }
    if (rentMinor === null || depositMinor === null) {
      onInvalid("Enter rent and deposit as plain amounts such as 4500 or 4500.50.");
      return;
    }
    if (noticeDays === undefined) {
      onInvalid(NOTICE_DAYS_HINT);
      return;
    }
    const terms: DraftLeaseTerms = {
      unitId: Number(unitId),
      tenantIds,
      start,
      end,
      rent: rentMinor,
      dueDay: Number(dueDay),
      deposit: depositMinor,
    };
    if (noticeDays !== null) terms.noticeDays = noticeDays;
    if (startedAlready) {
      const openingBalance = openingBalanceMinor(balance);
      if (openingBalance === null) {
        onInvalid(OPENING_BALANCE_HINT);
        return;
      }
      terms.trackingStart = trackingStart;
      terms.openingBalance = openingBalance;
    }
    onSubmit(terms);
  };

  const recordOptions: [RecordsFrom, string, string][] = [
    [
      "thisMonth",
      `From ${formatDay(thisMonthStart)}`,
      "Easiest. Tell Rentbook where the money stood on that day; it bills from there.",
    ],
    [
      "leaseStart",
      `From the lease start, ${start ? formatDay(start) : ""}`,
      "Rentbook bills every month since the start; you then record every payment made since then.",
    ],
  ];

  return (
    <form className="draft-lease" aria-label="Draft lease" onSubmit={submit}>
      <Section number={1} title="Unit & tenants">
        <Field label="Unit">
          {(id) => (
            <select id={id} value={unitId} onChange={(event) => setUnitId(event.target.value)}>
              <option value="">Choose a unit</option>
              {properties.map((property) => (
                <optgroup key={property.id} label={formatAddress(property.address)}>
                  {property.units.map((unit) => (
                    <option key={unit.id} value={unit.id}>
                      {unit.label}
                    </option>
                  ))}
                </optgroup>
              ))}
            </select>
          )}
        </Field>
        <div className="form-field">
          <span className="form-label">Tenants</span>
          <TenantPicker tenants={tenants} chosen={tenantIds} onChange={setTenantIds} />
        </div>
      </Section>

      <Section number={2} title="Term">
        <div className="form-row">
          <Field label="Start date">
            {(id) => <input id={id} type="date" value={start} onChange={(event) => chooseStart(event.target.value)} />}
          </Field>
          <Field label="End date">
            {(id) => (
              <input
                id={id}
                type="date"
                value={end}
                onChange={(event) => {
                  setEndChosen(true);
                  setEnd(event.target.value);
                }}
              />
            )}
          </Field>
        </div>
        <div className="form-shortcuts" role="group" aria-label="Term shortcuts">
          {TERMS.map(([months, label]) => (
            <button
              key={months}
              type="button"
              disabled={!start}
              onClick={() => {
                setEndChosen(true);
                setEnd(termEnd(start, months));
              }}
            >
              {label}
            </button>
          ))}
        </div>
        <Field label="Notice period (days)" hint="Optional — how many days before the end the tenant or you must give notice.">
          {(id) => (
            <input id={id} inputMode="numeric" value={notice} onChange={(event) => setNotice(event.target.value)} />
          )}
        </Field>
      </Section>

      <Section number={3} title="Money">
        <div className="form-row">
          <Field label="Monthly rent" currency={currency}>
            {(id) => <input id={id} inputMode="decimal" value={rent} onChange={(event) => setRent(event.target.value)} />}
          </Field>
          <Field label="Due day of the month">
            {(id) => (
              <input
                id={id}
                type="number"
                min={1}
                max={28}
                value={dueDay}
                onChange={(event) => {
                  setDueDayChosen(true);
                  setDueDay(event.target.value);
                }}
              />
            )}
          </Field>
        </div>
        <Field label="Deposit" currency={currency} hint="Optional — leave empty for no deposit.">
          {(id) => (
            <input id={id} inputMode="decimal" value={deposit} onChange={(event) => setDeposit(event.target.value)} />
          )}
        </Field>
        {rentMinor !== null && rentMinor > 0 && (
          <div className="form-shortcuts" role="group" aria-label="Deposit shortcuts">
            {[1, 2, 3].map((months) => (
              <button key={months} type="button" onClick={() => setDeposit(((rentMinor * months) / 100).toFixed(2))}>
                {months}× rent
              </button>
            ))}
          </div>
        )}
      </Section>

      {startedAlready ? (
        <Section number={4} title="Before Rentbook">
          <p className="form-lead">
            This lease started on {formatDay(start)}, before today, so Rentbook needs to know where things stood.
          </p>
          <fieldset className="choice-cards">
            <legend>Where should Rentbook's records for this lease begin?</legend>
            {recordOptions.map(([value, title, help]) => (
              <label key={value} className="choice-card">
                <input
                  type="radio"
                  name={recordsName}
                  checked={recordsFrom === value}
                  onChange={() => setRecordsFrom(value)}
                />
                <span>
                  <strong>{title}</strong>
                  <small>{help}</small>
                </span>
              </label>
            ))}
          </fieldset>
          <OpeningBalanceFields asOf={formatDay(trackingStart)} currency={currency} values={balance} onChange={setBalance} />
        </Section>
      ) : (
        start && (
          <p className="form-note">
            Starts {start === today ? "today" : "in the future"}: billing begins on {formatDay(start)}. Nothing else to
            set up.
          </p>
        )
      )}

      <div className="leases-form-actions">
        <button type="submit" className="btn-primary" disabled={busy}>
          Save draft
        </button>
        <button type="button" className="btn-secondary" onClick={onCancel} disabled={busy}>
          Cancel
        </button>
      </div>
    </form>
  );
}

function Section({ number, title, children }: { number: number; title: string; children: ReactNode }) {
  const headingId = useId();
  return (
    <section className="draft-lease-section" aria-labelledby={headingId}>
      <h3 id={headingId}>
        <span aria-hidden="true">{number}</span>
        {title}
      </h3>
      {children}
    </section>
  );
}

interface FieldProps {
  label: string;
  currency?: string;
  hint?: string;
  children: (id: string) => ReactNode;
}

/** A labelled field; the currency sits beside the input, outside the label, so the label reads as just its name. */
function Field({ label, currency, hint, children }: FieldProps) {
  const id = useId();
  return (
    <div className="form-field">
      <label htmlFor={id}>{label}</label>
      {currency ? (
        <div className="input-affix">
          {children(id)}
          <span aria-hidden="true">{currency}</span>
        </div>
      ) : (
        children(id)
      )}
      {hint && <small className="form-hint">{hint}</small>}
    </div>
  );
}
