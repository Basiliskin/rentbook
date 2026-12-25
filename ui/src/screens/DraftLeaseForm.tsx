import { useId, useRef, useState, type FormEvent, type ReactNode } from "react";
import type { DraftLeaseTerms, DraftTermSuggestionDto, PropertyDto, TenantDto } from "../ipc/contract";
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
  /** Asks Rust for the defaults a start date brings: term ends, due day and where records begin. */
  suggest: (start: string) => Promise<DraftTermSuggestionDto>;
  busy: boolean;
  onInvalid: (message: string) => void;
  onSubmit: (terms: DraftLeaseTerms) => void;
  onCancel: () => void;
}

type RecordsFrom = "thisMonth" | "leaseStart";

type NoSuggestion = "none" | "pending" | "failed";

const TERMS = [
  ["endSixMonths", "6 months"],
  ["endOneYear", "1 year"],
  ["endTwoYears", "2 years"],
] as const;

const NO_SUGGESTION: Record<NoSuggestion, string> = {
  none: "Choose a start date.",
  pending: "Rentbook is still working out the dates for this start. Save again in a moment.",
  failed: "Rentbook could not work out the dates for this start. Try again, or choose another start date.",
};

export function DraftLeaseForm({
  properties,
  tenants,
  currency,
  suggest,
  busy,
  onInvalid,
  onSubmit,
  onCancel,
}: DraftLeaseFormProps) {
  const [unitId, setUnitId] = useState("");
  const [tenantIds, setTenantIds] = useState<number[]>([]);
  const [start, setStart] = useState("");
  const [end, setEnd] = useState("");
  const [rent, setRent] = useState("");
  const [dueDay, setDueDay] = useState("1");
  const [deposit, setDeposit] = useState("");
  const [notice, setNotice] = useState("");
  const [recordsFrom, setRecordsFrom] = useState<RecordsFrom>("thisMonth");
  const [balance, setBalance] = useState(ALL_SQUARE);
  const [suggestionState, setSuggestionState] = useState<NoSuggestion | DraftTermSuggestionDto>("none");
  // Refs, not state: an answer arriving late must see what was chosen since it was asked for.
  const latestRequest = useRef(0);
  const endChosen = useRef(false);
  const dueDayChosen = useRef(false);
  const recordsName = useId();

  const suggestion = typeof suggestionState === "object" ? suggestionState : null;
  const trackingStartDefault = suggestion?.startedAlready ? suggestion.trackingStartDefault : null;
  const trackingStart = recordsFrom === "leaseStart" ? start : trackingStartDefault;
  const rentMinor = toMinorUnits(rent);

  const chooseStart = async (value: string) => {
    const request = ++latestRequest.current;
    setStart(value);
    setSuggestionState(value ? "pending" : "none");
    if (!value) return;
    const answer = await suggest(value).catch(() => null);
    if (request !== latestRequest.current) return;
    if (!answer || (answer.startedAlready && !answer.trackingStartDefault)) {
      setSuggestionState("failed");
      return;
    }
    setSuggestionState(answer);
    if (!endChosen.current) setEnd(answer.endOneYear);
    if (!dueDayChosen.current) setDueDay(String(answer.dueDayDefault));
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
    if (typeof suggestionState === "string") {
      onInvalid(NO_SUGGESTION[suggestionState]);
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
    if (trackingStart && suggestionState.startedAlready) {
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
      `From ${trackingStartDefault ? formatDay(trackingStartDefault) : ""}`,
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
            {(id) => <input id={id} type="date" value={start} onChange={(event) => void chooseStart(event.target.value)} />}
          </Field>
          <Field label="End date">
            {(id) => (
              <input
                id={id}
                type="date"
                value={end}
                onChange={(event) => {
                  endChosen.current = true;
                  setEnd(event.target.value);
                }}
              />
            )}
          </Field>
        </div>
        <div className="form-shortcuts" role="group" aria-label="Term shortcuts">
          {TERMS.map(([term, label]) => (
            <button
              key={term}
              type="button"
              disabled={!suggestion}
              onClick={() => {
                if (!suggestion) return;
                endChosen.current = true;
                setEnd(suggestion[term]);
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
                  dueDayChosen.current = true;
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

      {suggestionState === "failed" && (
        <div>
          <p className="form-note" role="status">
            {NO_SUGGESTION.failed}
          </p>
          <button type="button" className="btn-secondary btn-small" onClick={() => void chooseStart(start)}>
            Try again
          </button>
        </div>
      )}
      {trackingStart && suggestion?.startedAlready ? (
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
        suggestion && (
          <p className="form-note">
            Starts {suggestion.startsToday ? "today" : "in the future"}: billing begins on {formatDay(start)}. Nothing
            else to set up.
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
