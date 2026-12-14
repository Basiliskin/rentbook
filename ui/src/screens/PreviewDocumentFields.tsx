import { useId, useState, type FormEvent } from "react";
import { errorMessage, type DocumentDto } from "../ipc/contract";
import type { Call } from "../ipc/invoke";

interface FieldEditorProps {
  label: string;
  stored: string;
  multiline?: boolean;
  onSave: (text: string) => Promise<void>;
  onRefusal: (message: string | null) => void;
}

function FieldEditor({ label, stored, multiline = false, onSave, onRefusal }: FieldEditorProps) {
  const id = useId();
  // null while the field shows the stored value, so a reload's value appears as soon as it arrives.
  const [draft, setDraft] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const value = draft ?? stored;
  const editing = draft !== null && draft !== stored;

  const save = async (event: FormEvent) => {
    event.preventDefault();
    if (!editing) return;
    setBusy(true);
    onRefusal(null);
    try {
      await onSave(draft);
      setDraft(null);
    } catch (failure) {
      onRefusal(errorMessage(failure));
    } finally {
      setBusy(false);
    }
  };

  const cancel = () => {
    setDraft(null);
    onRefusal(null);
  };

  return (
    <form className="preview-document-field" onSubmit={(event) => void save(event)}>
      <label className="preview-document-label" htmlFor={id}>
        {label}
      </label>
      {multiline ? (
        <textarea id={id} rows={3} value={value} disabled={busy} onChange={(event) => setDraft(event.target.value)} />
      ) : (
        <input id={id} type="text" value={value} disabled={busy} onChange={(event) => setDraft(event.target.value)} />
      )}
      {editing && (
        <div className="preview-document-actions">
          <button type="submit" className="btn-small" aria-label={`Save ${label.toLowerCase()}`} disabled={busy}>
            Save
          </button>
          <button type="button" className="btn-ghost" aria-label={`Cancel ${label.toLowerCase()}`} disabled={busy} onClick={cancel}>
            Cancel
          </button>
        </div>
      )}
    </form>
  );
}

interface PreviewDocumentFieldsProps {
  call: Call;
  document: DocumentDto;
  onReload: () => Promise<void>;
  onRefusal: (message: string | null) => void;
}

export function PreviewDocumentFields({ call, document, onReload, onRefusal }: PreviewDocumentFieldsProps) {
  const rename = async (name: string) => {
    await call("rename_document", { id: document.id, name });
    await onReload();
  };

  const setNote = async (note: string) => {
    await call("set_document_note", { id: document.id, note });
    await onReload();
  };

  return (
    <div className="preview-document-fields">
      <FieldEditor label="Name" stored={document.originalName} onSave={rename} onRefusal={onRefusal} />
      <FieldEditor label="Note" stored={document.note ?? ""} multiline onSave={setNote} onRefusal={onRefusal} />
    </div>
  );
}
