import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { errorMessage, type DocumentDto } from "../ipc/contract";
import type { Call } from "../ipc/invoke";

interface DocumentPickerProps {
  call: Call;
  label?: string;
  alreadyHere: { id: number }[];
  /** Rejects when the document could not be linked; the picker then shows why and stays open. */
  onPick: (documentId: number, name: string) => Promise<void>;
  onClose: () => void;
}

interface Found {
  search: string;
  documents: DocumentDto[];
}

const SEARCH_DELAY_MS = 300;

export function DocumentPicker({
  call,
  label = "Link an existing document",
  alreadyHere,
  onPick,
  onClose,
}: DocumentPickerProps) {
  const [searchText, setSearchText] = useState("");
  const [search, setSearch] = useState("");
  const [found, setFound] = useState<Found | null>(null);
  const [searchError, setSearchError] = useState<string | null>(null);
  const [linkError, setLinkError] = useState<string | null>(null);
  const linking = useRef(false);
  const latestRequest = useRef(0);
  const hereIds = new Set(alreadyHere.map((document) => document.id));

  useEffect(() => {
    const timer = setTimeout(() => setSearch(searchText), SEARCH_DELAY_MS);
    return () => clearTimeout(timer);
  }, [searchText]);

  useEffect(() => {
    const requestNumber = ++latestRequest.current;
    call("browse_documents", {
      filter: { search: search === "" ? null : search, linkedState: "all", records: [], fileTypes: [] },
    }).then(
      ({ documents }) => {
        if (requestNumber !== latestRequest.current) return;
        setSearchError(null);
        setFound({ search, documents });
      },
      (failure) => {
        if (requestNumber === latestRequest.current) setSearchError(errorMessage(failure));
      },
    );
  }, [call, search]);

  const pick = async (document: DocumentDto) => {
    if (linking.current) return;
    linking.current = true;
    setLinkError(null);
    try {
      await onPick(document.id, document.originalName);
    } catch (failure) {
      setLinkError(errorMessage(failure));
    } finally {
      linking.current = false;
    }
  };

  // Stopped here so that Escape closes the picker and not the panel around it.
  const closeOnEscape = (event: KeyboardEvent) => {
    if (event.key !== "Escape") return;
    event.stopPropagation();
    onClose();
  };

  return (
    <div className="document-picker" role="group" aria-label={label} onKeyDown={closeOnEscape}>
      <div className="document-picker-head">
        <input
          type="search"
          autoFocus
          autoComplete="off"
          placeholder="Search stored documents by name"
          aria-label="Search stored documents"
          value={searchText}
          onChange={(event) => setSearchText(event.currentTarget.value)}
        />
        <button type="button" className="btn-ghost" onClick={onClose}>
          Cancel
        </button>
      </div>
      {linkError !== null && (
        <p className="document-picker-error" role="alert">
          {linkError}
        </p>
      )}
      {searchError !== null ? (
        <p className="document-picker-error" role="alert">
          {searchError}
        </p>
      ) : found === null ? (
        <p className="document-picker-note">Loading stored documents…</p>
      ) : found.documents.length === 0 ? (
        <p className="document-picker-note" role="status">
          {found.search === "" ? "No stored documents yet." : `No stored document matches “${found.search}”.`}
        </p>
      ) : (
        <ul className="document-picker-results" aria-label="Stored documents">
          {found.documents.map((document) => (
            <li key={document.id}>
              <button type="button" disabled={hereIds.has(document.id)} onClick={() => void pick(document)}>
                <span className="document-picker-name">{document.originalName}</span>
                <small>
                  Added {document.addedAt}
                  {hereIds.has(document.id) && " · Already here"}
                </small>
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
