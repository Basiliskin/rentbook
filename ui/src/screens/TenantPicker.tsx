import { useId, useState, type KeyboardEvent } from "react";
import type { TenantDto } from "../ipc/contract";

interface TenantPickerProps {
  tenants: TenantDto[];
  chosen: number[];
  onChange: (tenantIds: number[]) => void;
}

const SHOWN = 8;

function initials(name: string): string {
  const words = name.replace(/^(Mr|Mrs|Ms|Dr)\.?\s+/i, "").split(/\s+/).filter(Boolean);
  return ((words[0]?.[0] ?? "?") + (words[1]?.[0] ?? "")).toUpperCase();
}

const matches = (tenant: TenantDto, query: string) =>
  [tenant.displayName, tenant.email ?? "", tenant.phone ?? ""]
    .join(" ")
    .toLowerCase()
    .includes(query.trim().toLowerCase());

/** Chosen tenants as a list with Remove, plus a search to add more; scales to any number of tenants. */
export function TenantPicker({ tenants, chosen, onChange }: TenantPickerProps) {
  const [query, setQuery] = useState("");
  const [open, setOpen] = useState(false);
  const listId = useId();
  const nameOf = (id: number) => tenants.find((tenant) => tenant.id === id)?.displayName ?? `Tenant ${id}`;
  const available = tenants.filter((tenant) => !chosen.includes(tenant.id) && matches(tenant, query));
  const shown = available.slice(0, SHOWN);

  const add = (id: number) => {
    onChange([...chosen, id]);
    setQuery("");
  };

  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key === "Enter") {
      event.preventDefault();
      if (shown[0]) add(shown[0].id);
    }
    if (event.key === "Escape" && open) {
      event.stopPropagation();
      setOpen(false);
    }
  };

  if (tenants.length === 0) return <p className="tenant-picker-empty">Add a tenant first.</p>;

  return (
    <div className="tenant-picker">
      {chosen.length > 0 && (
        <ul className="tenant-picker-chosen" aria-label="Chosen tenants">
          {chosen.map((id) => (
            <li key={id}>
              <span className="tenant-picker-avatar" aria-hidden="true">
                {initials(nameOf(id))}
              </span>
              <span className="tenant-picker-name">{nameOf(id)}</span>
              <button
                type="button"
                aria-label={`Remove ${nameOf(id)}`}
                onClick={() => onChange(chosen.filter((other) => other !== id))}
              >
                ✕
              </button>
            </li>
          ))}
        </ul>
      )}
      {chosen.length < tenants.length && (
        <div className="tenant-picker-search">
          <input
            aria-label="Find a tenant"
            aria-controls={listId}
            aria-expanded={open}
            autoComplete="off"
            placeholder={chosen.length ? "Add another tenant…" : "Search tenants by name, email or phone…"}
            value={query}
            onFocus={() => setOpen(true)}
            onBlur={() => setOpen(false)}
            onChange={(event) => {
              setQuery(event.target.value);
              setOpen(true);
            }}
            onKeyDown={onKeyDown}
          />
          {(open || query.trim() !== "") && (
            <ul id={listId} className="tenant-picker-results" aria-label="Matching tenants">
              {shown.map((tenant) => (
                <li key={tenant.id}>
                  <button
                    type="button"
                    onMouseDown={(event) => event.preventDefault()}
                    onClick={() => add(tenant.id)}
                  >
                    <span className="tenant-picker-avatar" aria-hidden="true">
                      {initials(tenant.displayName)}
                    </span>
                    {tenant.displayName}
                    {(tenant.email || tenant.phone) && <small>{tenant.email ?? tenant.phone}</small>}
                  </button>
                </li>
              ))}
              {shown.length === 0 && <li className="tenant-picker-none">No tenant matches “{query.trim()}”.</li>}
              {available.length > SHOWN && (
                <li className="tenant-picker-none">{available.length - SHOWN} more — keep typing to narrow down.</li>
              )}
            </ul>
          )}
        </div>
      )}
    </div>
  );
}
