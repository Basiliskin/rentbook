interface BulkDeleteConfirmProps {
  count: number;
  busy: boolean;
  onYes: () => void;
  onCancel: () => void;
}

function question(count: number): string {
  return count === 1 ? "Delete 1 document and its links?" : `Delete ${count} documents and their links?`;
}

export function BulkDeleteConfirm({ count, busy, onYes, onCancel }: BulkDeleteConfirmProps) {
  return (
    <div className="bulk-delete-confirm" role="group" aria-label="Confirm delete">
      <span>{question(count)}</span>
      <button type="button" className="btn-small ghost" disabled={busy} onClick={onYes}>
        Yes
      </button>
      <button type="button" className="btn-ghost" onClick={onCancel}>
        Cancel
      </button>
    </div>
  );
}
