import { useState, type FormEvent } from "react";
import type { AddressInput } from "../ipc/contract";
import { SUPPORTED_COUNTRIES } from "../ipc/countries";

interface AddressFormProps {
  title: string;
  initial: AddressInput | null;
  busy: boolean;
  onSubmit: (address: AddressInput) => Promise<boolean>;
  onCancel?: () => void;
}

const orNull = (text: string) => (text.trim() === "" ? null : text);

export function AddressForm({ title, initial, busy, onSubmit, onCancel }: AddressFormProps) {
  const [street, setStreet] = useState(initial?.street ?? "");
  const [houseNumber, setHouseNumber] = useState(initial?.houseNumber ?? "");
  const [city, setCity] = useState(initial?.city ?? "");
  const [postalCode, setPostalCode] = useState(initial?.postalCode ?? "");
  const [country, setCountry] = useState(initial?.country ?? "");

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    const saved = await onSubmit({
      street,
      houseNumber: orNull(houseNumber),
      city,
      postalCode: orNull(postalCode),
      country,
    });
    if (saved) {
      setStreet("");
      setHouseNumber("");
      setCity("");
      setPostalCode("");
      setCountry("");
    }
  };

  return (
    <form className="properties-form" aria-label={title} onSubmit={submit}>
      <div className="address-fields">
        <label>
          Street
          <input required value={street} onChange={(event) => setStreet(event.target.value)} />
        </label>
        <label>
          House number
          <input value={houseNumber} onChange={(event) => setHouseNumber(event.target.value)} />
        </label>
        <label>
          City
          <input required value={city} onChange={(event) => setCity(event.target.value)} />
        </label>
        <label>
          Postal code
          <input value={postalCode} onChange={(event) => setPostalCode(event.target.value)} />
        </label>
        <label>
          Country
          <select required value={country} onChange={(event) => setCountry(event.target.value)}>
            <option value="" disabled>
              Choose a country
            </option>
            {SUPPORTED_COUNTRIES.map(({ code, name }) => (
              <option key={code} value={code}>
                {name}
              </option>
            ))}
          </select>
        </label>
      </div>
      <div className="properties-form-actions">
        <button type="submit" className="btn-primary" disabled={busy}>
          {title}
        </button>
        {onCancel && (
          <button type="button" className="btn-secondary" onClick={onCancel} disabled={busy}>
            Cancel
          </button>
        )}
      </div>
    </form>
  );
}
