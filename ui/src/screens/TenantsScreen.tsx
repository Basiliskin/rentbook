import { useCallback, useEffect, useState, type FormEvent } from "react";
import {
  errorKind,
  errorMessage,
  type ErrorKind,
  type TenantDto,
  type TenantFields,
} from "../ipc/contract";
import type { Call } from "../ipc/invoke";

interface TenantsScreenProps {
  call: Call;
}

const REFUSALS: Partial<Record<ErrorKind, string>> = {
  Validation: "A tenant needs a name. Enter at least one non-blank character.",
  InvalidEmail: "Check the email — it needs one @ and a domain like example.com.",
};

function refusalText(failure: unknown): string {
  return REFUSALS[errorKind(failure)] ?? errorMessage(failure);
}

export function TenantsScreen({ call }: TenantsScreenProps) {
  const [tenants, setTenants] = useState<TenantDto[] | null>(null);
  const [editingId, setEditingId] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const reload = useCallback(async () => {
    setTenants(await call("list_tenants"));
  }, [call]);

  useEffect(() => {
    reload().catch((failure) => setError(errorMessage(failure)));
  }, [reload]);

  const save = async (change: () => Promise<unknown>) => {
    setBusy(true);
    setError(null);
    try {
      await change();
      setEditingId(null);
      await reload();
      return true;
    } catch (failure) {
      setError(refusalText(failure));
      return false;
    } finally {
      setBusy(false);
    }
  };

  const startEditing = (tenantId: number | null) => {
    setError(null);
    setEditingId(tenantId);
  };

  return (
    <section className="tenants" aria-labelledby="tenants-title">
      <h2 id="tenants-title">Tenants</h2>
      {error && (
        <p className="tenants-error" role="alert">
          {error}
        </p>
      )}
      {tenants === null ? (
        !error && <p>Loading…</p>
      ) : (
        <>
          {tenants.length === 0 && <p>No tenants yet.</p>}
          <ul className="tenants-list">
            {tenants.map((tenant) => (
              <li key={tenant.id} className="tenant">
                {editingId === tenant.id ? (
                  <TenantForm
                    key={tenant.id}
                    title={`Edit tenant ${tenant.displayName}`}
                    initial={tenant}
                    busy={busy}
                    onCancel={() => startEditing(null)}
                    onSubmit={(fields) =>
                      save(() => call("edit_tenant", { tenantId: tenant.id, ...fields }))
                    }
                  />
                ) : (
                  <>
                    <span className="tenant-name">{tenant.displayName}</span>
                    <span className="tenant-contact">
                      {[tenant.phone, tenant.email].filter(Boolean).join(" · ")}
                    </span>
                    {tenant.notes && <span className="tenant-notes">{tenant.notes}</span>}
                    <button type="button" onClick={() => startEditing(tenant.id)}>
                      Edit tenant {tenant.displayName}
                    </button>
                  </>
                )}
              </li>
            ))}
          </ul>
          <TenantForm
            title="Add tenant"
            initial={null}
            busy={busy}
            onSubmit={(fields) => save(() => call("add_tenant", fields))}
          />
        </>
      )}
    </section>
  );
}

interface TenantFormProps {
  title: string;
  initial: TenantDto | null;
  busy: boolean;
  onSubmit: (fields: TenantFields) => Promise<boolean>;
  onCancel?: () => void;
}

const optional = (text: string) => (text.trim() === "" ? null : text);

function TenantForm({ title, initial, busy, onSubmit, onCancel }: TenantFormProps) {
  const [displayName, setDisplayName] = useState(initial?.displayName ?? "");
  const [phone, setPhone] = useState(initial?.phone ?? "");
  const [email, setEmail] = useState(initial?.email ?? "");
  const [notes, setNotes] = useState(initial?.notes ?? "");

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    const saved = await onSubmit({
      displayName,
      phone: optional(phone),
      email: optional(email),
      notes: optional(notes),
    });
    if (saved && initial === null) {
      setDisplayName("");
      setPhone("");
      setEmail("");
      setNotes("");
    }
  };

  return (
    <form className="tenants-form" aria-label={title} onSubmit={submit}>
      <label>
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
      <label>
        Notes
        <textarea rows={2} value={notes} onChange={(event) => setNotes(event.target.value)} />
      </label>
      <div className="tenants-form-actions">
        <button type="submit" disabled={busy}>
          {title}
        </button>
        {onCancel && (
          <button type="button" onClick={onCancel} disabled={busy}>
            Cancel
          </button>
        )}
      </div>
    </form>
  );
}
