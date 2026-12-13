interface DocumentSelectionTrayProps {
  selectedCount: number;
  shownCount: number;
  allShownSelected: boolean;
  onSelectAllShown: () => void;
  onDeselectShown: () => void;
  onClear: () => void;
  onLinkTo: () => void;
}

export function DocumentSelectionTray({
  selectedCount,
  shownCount,
  allShownSelected,
  onSelectAllShown,
  onDeselectShown,
  onClear,
  onLinkTo,
}: DocumentSelectionTrayProps) {
  return (
    <div className="doc-selection-tray" role="region" aria-label="Selection">
      <span className="doc-selection-tray-count">{selectedCount} selected</span>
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
      <button type="button" onClick={onClear}>
        Clear
      </button>
    </div>
  );
}
