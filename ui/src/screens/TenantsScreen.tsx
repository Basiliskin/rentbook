import { useCallback, useEffect, useState, type FormEvent } from "react";
import {
  errorKind,
  errorMessage,
  type ErrorKind,
  type LeaseRowDto,
  type TenantDto,
  type TenantFields,
} from "../ipc/contract";
import type { Call, RawCall } from "../ipc/invoke";
import { DocumentsPanel } from "./DocumentsPanel";
import { currentLeaseCount } from "./leaseDisplay";
import { SlideOver } from "./SlideOver";

interface TenantsScreenProps {
  call: Call;
  callRaw: RawCall;
  openRequest?: number;
}

type Panel =
  | { kind: "addTenant" }
  | { kind: "editTenant"; tenantId: number }
  | { kind: "documents"; tenantId: number };

interface Records {
  tenants: TenantDto[];
  leases: LeaseRowDto[];
}

const REFUSALS: Partial<Record<ErrorKind, string>> = {
  Validation: "A tenant needs a name. Enter at least one non-blank character.",
  InvalidEmail: "Check the email — it needs one @ and a domain like example.com.",
};

function refusalText(failure: unknown): string {
  return REFUSALS[errorKind(failure)] ?? errorMessage(failure);
}

export function TenantsScreen({ call, callRaw, openRequest = 0 }: TenantsScreenProps) {
  const [records, setRecords] = useState<Records | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [panel, setPanel] = useState<Panel | null>(null);
  const [refusal, setRefusal] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const reload = useCallback(async () => {
    const [tenants, leases] = await Promise.all([call("list_tenants"), call("list_leases")]);
    setRecords({ tenants, leases });
  }, [call]);

  useEffect(() => {
    reload().catch((failure) => setLoadError(errorMessage(failure)));
  }, [reload]);

  const openPanel = useCallback((next: Panel) => {
    setRefusal(null);
    setPanel(next);
  }, []);

  useEffect(() => {
    if (openRequest > 0) openPanel({ kind: "addTenant" });
  }, [openRequest, openPanel]);

  const closePanel = () => {
    setRefusal(null);
    setPanel(null);
  };

  const save = async (change: () => Promise<unknown>) => {
    setBusy(true);
    setRefusal(null);
    try {
      await change();
    } catch (failure) {
      setRefusal(refusalText(failure));
      setBusy(false);
      return;
    }
    setPanel(null);
    setBusy(false);
    await reload().catch((failure) => setLoadError(errorMessage(failure)));
  };

  const editing =
    panel?.kind === "editTenant"
      ? records?.tenants.find((tenant) => tenant.id === panel.tenantId)
      : undefined;

  return (
    <section className="tenants" aria-labelledby="tenants-title">
      <h2 id="tenants-title" className="tenants-title">
        Tenants
      </h2>
      {loadError && (
        <p className="tenants-error" role="alert">
          {loadError}
        </p>
      )}
      {records === null ? (
        !loadError && <p>Loading…</p>
      ) : records.tenants.length === 0 ? (
        <p>No tenants yet.</p>
      ) : (
        <section className="card flush">
          <table className="table" aria-label="Tenants">
            <thead>
              <tr>
                <th>Name</th>
                <th>Phone</th>
                <th>Email</th>
                <th className="num">Leases</th>
                <th />
              </tr>
            </thead>
            <tbody>
              {records.tenants.map((tenant) => (
                <TenantRow
                  key={tenant.id}
                  tenant={tenant}
                  leaseCount={currentLeaseCount(tenant.id, records.leases)}
                  onEdit={() => openPanel({ kind: "editTenant", tenantId: tenant.id })}
                  onDocuments={() => openPanel({ kind: "documents", tenantId: tenant.id })}
                />
              ))}
            </tbody>
          </table>
        </section>
      )}
      {panel?.kind === "addTenant" && (
        <SlideOver title="Add tenant" refusal={refusal} onClose={closePanel}>
          <TenantForm
            title="Add tenant"
            initial={null}
            busy={busy}
            onCancel={closePanel}
            onSubmit={(fields) => save(() => call("add_tenant", fields))}
          />
        </SlideOver>
      )}
      {editing && (
        <SlideOver
          title={`Edit tenant ${editing.displayName}`}
          refusal={refusal}
          onClose={closePanel}
        >
          <TenantForm
            key={editing.id}
            title={`Edit tenant ${editing.displayName}`}
            initial={editing}
            busy={busy}
            onCancel={closePanel}
            onSubmit={(fields) => save(() => call("edit_tenant", { tenantId: editing.id, ...fields }))}
          />
        </SlideOver>
      )}
      {panel?.kind === "documents" && (
        <SlideOver title="Documents" refusal={refusal} onClose={closePanel}>
          <DocumentsPanel
            call={call}
            callRaw={callRaw}
            entityKind="tenant"
            entityId={panel.tenantId}
            onRefusal={setRefusal}
          />
        </SlideOver>
      )}
    </section>
  );
}

interface TenantRowProps {
  tenant: TenantDto;
  leaseCount: number;
  onEdit: () => void;
  onDocuments: () => void;
}

function TenantRow({ tenant, leaseCount, onEdit, onDocuments }: TenantRowProps) {
  return (
    <tr>
      <td className="strong">
        <span className="avatar" aria-hidden="true">
          {Array.from(tenant.displayName)[0]}
        </span>
        <span>{tenant.displayName}</span>
      </td>
      <td className="muted">{tenant.phone ?? "—"}</td>
      <td className="muted">{tenant.email ?? "—"}</td>
      <td className="num">{leaseCount}</td>
      <td className="num">
        <button
          type="button"
          className="btn-ghost"
          aria-label={`Edit tenant ${tenant.displayName}`}
          onClick={onEdit}
        >
          Edit
        </button>
        <button
          type="button"
          className="btn-ghost"
          aria-label={`Documents for tenant ${tenant.displayName}`}
          onClick={onDocuments}
        >
          Documents
        </button>
      </td>
    </tr>
  );
}

interface TenantFormProps {
  title: string;
  initial: TenantDto | null;
  busy: boolean;
  onSubmit: (fields: TenantFields) => Promise<void>;
  onCancel: () => void;
}

const optional = (text: string) => (text.trim() === "" ? null : text);

function TenantForm({ title, initial, busy, onSubmit, onCancel }: TenantFormProps) {
  const [displayName, setDisplayName] = useState(initial?.displayName ?? "");
  const [phone, setPhone] = useState(initial?.phone ?? "");
  const [email, setEmail] = useState(initial?.email ?? "");
  const [notes, setNotes] = useState(initial?.notes ?? "");

  const submit = (event: FormEvent) => {
    event.preventDefault();
    void onSubmit({
      displayName,
      phone: optional(phone),
      email: optional(email),
      notes: optional(notes),
    });
  };

  return (
    <form className="slide-over-form" aria-label={title} onSubmit={submit}>
      <label className="span2">
        Display name
        <input value={displayName} onChange={(event) => setDisplayName(event.target.value)} />
      </label>
      <label>
        Phone
        <input
          type="tel"
          autoComplete="off"
          value={phone}
          onChange={(event) => setPhone(event.target.value)}
        />
      </label>
      <label>
        Email
        <input
          inputMode="email"
          autoComplete="off"
          value={email}
          onChange={(event) => setEmail(event.target.value)}
        />
      </label>
      <label className="span2">
        Notes
        <textarea rows={3} value={notes} onChange={(event) => setNotes(event.target.value)} />
      </label>
      <div className="tenants-form-actions span2">
        <button type="submit" className="btn-primary" disabled={busy}>
          Save tenant
        </button>
        <button type="button" className="btn-secondary" onClick={onCancel} disabled={busy}>
          Cancel
        </button>
      </div>
    </form>
  );
}
