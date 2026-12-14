import { useState } from "react";
import { BulkDeleteConfirm } from "./BulkDeleteConfirm";

interface DocumentSelectionTrayProps {
  selectedCount: number;
  shownCount: number;
  allShownSelected: boolean;
  onSelectAllShown: () => void;
  onDeselectShown: () => void;
  onClear: () => void;
  onLinkTo: () => void;
  onDelete: () => Promise<void>;
}

export function DocumentSelectionTray({
  selectedCount,
  shownCount,
  allShownSelected,
  onSelectAllShown,
  onDeselectShown,
  onClear,
  onLinkTo,
  onDelete,
}: DocumentSelectionTrayProps) {
  const [confirming, setConfirming] = useState(false);
  const [busy, setBusy] = useState(false);

  const confirmDelete = async () => {
    setBusy(true);
    await onDelete();
    setBusy(false);
    setConfirming(false);
  };

  return (
    <div className="doc-selection-tray" role="region" aria-label="Selection">
      <span className="doc-selection-tray-count">{selectedCount} selected</span>
      {confirming ? (
        <BulkDeleteConfirm
          count={selectedCount}
          busy={busy}
          onYes={() => void confirmDelete()}
          onCancel={() => setConfirming(false)}
        />
      ) : (
        <>
          {allShownSelected ? (
            <button type="button" onClick={onDeselectShown}>
              Deselect shown
            </button>
          ) : (
            <button type="button" onClick={onSelectAllShown}>
              Select all {shownCount} shown
            </button>
          )}
          <button type="button" onClick={onLinkTo}>
            Link to…
          </button>
          <button type="button" onClick={() => setConfirming(true)}>
            Delete
          </button>
          <button type="button" onClick={onClear}>
            Clear
          </button>
        </>
      )}
    </div>
  );
}
