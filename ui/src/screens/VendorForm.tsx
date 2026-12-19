import { useState, type FormEvent } from "react";
import type { VendorInput, VendorRowDto } from "../ipc/contract";

interface VendorFormProps {
  title: string;
  initial: VendorRowDto | null;
  busy: boolean;
  onSubmit: (details: VendorInput) => void;
  onCancel: () => void;
}

const optional = (text: string) => (text.trim() === "" ? null : text);

export function VendorForm({ title, initial, busy, onSubmit, onCancel }: VendorFormProps) {
  const [name, setName] = useState(initial?.name ?? "");
  const [phone, setPhone] = useState(initial?.phone ?? "");
  const [email, setEmail] = useState(initial?.email ?? "");
  const [address, setAddress] = useState(initial?.address ?? "");
  const [businessNumber, setBusinessNumber] = useState(initial?.businessNumber ?? "");
  const [note, setNote] = useState(initial?.note ?? "");

  const submit = (event: FormEvent) => {
    event.preventDefault();
    onSubmit({
      name,
      phone: optional(phone),
      email: optional(email),
      address: optional(address),
      businessNumber: optional(businessNumber),
      note: optional(note),
    });
  };

  return (
    <form className="slide-over-form" aria-label={title} onSubmit={submit}>
      <label className="span2">
        Name
        <input value={name} onChange={(event) => setName(event.target.value)} />
      </label>
      <label>
        Phone
        <input type="tel" autoComplete="off" value={phone} onChange={(event) => setPhone(event.target.value)} />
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
        Address
        <input autoComplete="off" value={address} onChange={(event) => setAddress(event.target.value)} />
      </label>
      <label className="span2">
        Business number
        <input
          autoComplete="off"
          value={businessNumber}
          onChange={(event) => setBusinessNumber(event.target.value)}
        />
      </label>
      <label className="span2">
        Note
        <textarea rows={3} value={note} onChange={(event) => setNote(event.target.value)} />
      </label>
      <div className="vendors-form-actions span2">
        <button type="submit" className="btn-primary" disabled={busy}>
          Save vendor
        </button>
        <button type="button" className="btn-secondary" onClick={onCancel} disabled={busy}>
          Cancel
        </button>
      </div>
    </form>
  );
}
