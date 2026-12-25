import { useState, type FormEvent } from "react";
import { errorMessage, type ExpenseCategoryRowDto } from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { SlideOver } from "./SlideOver";

interface ExpenseCategoryFormProps {
  call: Call;
  category: ExpenseCategoryRowDto | null;
  onSaved: () => void;
  onClose: () => void;
}

export function ExpenseCategoryForm({ call, category, onSaved, onClose }: ExpenseCategoryFormProps) {
  const [name, setName] = useState(category?.name ?? "");
  const [refusal, setRefusal] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const title = category ? `Rename category ${category.name}` : "Add category";

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    setBusy(true);
    setRefusal(null);
    try {
      if (category) {
        await call("rename_expense_category", { categoryId: category.id, name });
      } else {
        await call("add_expense_category", { name });
      }
    } catch (failure) {
      setRefusal(errorMessage(failure));
      setBusy(false);
      return;
    }
    onSaved();
  };

  return (
    <SlideOver title={title} refusal={refusal} onClose={onClose}>
      <form className="slide-over-form" aria-label={title} onSubmit={submit}>
        <label className="span2">
          Name
          <input autoComplete="off" value={name} onChange={(event) => setName(event.target.value)} />
        </label>
        <div className="settings-categories-form-actions span2">
          <button type="submit" className="btn-primary" disabled={busy}>
            {category ? "Save name" : "Save category"}
          </button>
          <button type="button" className="btn-secondary" onClick={onClose} disabled={busy}>
            Cancel
          </button>
        </div>
      </form>
    </SlideOver>
  );
}
