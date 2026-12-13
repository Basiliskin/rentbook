import { useEffect, useRef, useState, type MouseEvent, type RefObject } from "react";
import type { DocumentDto, DocumentFileType } from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { useDocumentBlobUrl, type LoadLimiter } from "./useDocumentBlobUrl";

const TYPE_LABEL: Record<DocumentFileType, string> = { image: "Image", pdf: "PDF", other: "File" };

function useInView(ref: RefObject<HTMLElement | null>): boolean {
  const [inView, setInView] = useState(false);

  useEffect(() => {
    const element = ref.current;
    if (!element) return;
    const observer = new IntersectionObserver(
      (entries) => setInView(entries[entries.length - 1].isIntersecting),
      { rootMargin: "200px" },
    );
    observer.observe(element);
    return () => observer.disconnect();
  }, [ref]);

  return inView;
}

interface ThumbnailProps {
  call: Call;
  document: DocumentDto;
  limiter: LoadLimiter;
  tileRef: RefObject<HTMLElement | null>;
}

function Thumbnail({ call, document, limiter, tileRef }: ThumbnailProps) {
  const inView = useInView(tileRef);
  const mime = document.viewableMime ?? "";
  const url = useDocumentBlobUrl(call, inView ? document.id : null, mime, { limiter });

  return url === null ? (
    <span className="doc-tile-placeholder">Image</span>
  ) : (
    <img className="doc-tile-image" src={url} alt="" />
  );
}

function tileClass(highlighted: boolean, selected: boolean): string {
  return ["doc-tile", highlighted && "doc-tile-highlight", selected && "doc-tile-selected"].filter(Boolean).join(" ");
}

interface TileProps {
  call: Call;
  document: DocumentDto;
  limiter: LoadLimiter;
  highlighted: boolean;
  confirming: boolean;
  selected: boolean;
  selecting: boolean;
  onOpen: () => void;
  onSelect: (range: boolean) => void;
  onEditLinks: () => void;
  onAskDelete: () => void;
  onCancelDelete: () => void;
  onDelete: () => void;
}

export function DocumentTile({
  call,
  document,
  limiter,
  highlighted,
  confirming,
  selected,
  selecting,
  onOpen,
  onSelect,
  onEditLinks,
  onAskDelete,
  onCancelDelete,
  onDelete,
}: TileProps) {
  const tileRef = useRef<HTMLLIElement>(null);
  const isImage = document.fileType === "image";

  useEffect(() => {
    if (highlighted) tileRef.current?.scrollIntoView({ block: "center", behavior: "smooth" });
  }, [highlighted]);

  const clickCard = (event: MouseEvent) => {
    if (selecting) onSelect(event.shiftKey);
    else onOpen();
  };

  return (
    <li ref={tileRef} className={tileClass(highlighted, selected)}>
      <input
        type="checkbox"
        className="doc-tile-check"
        aria-label={`Select ${document.originalName}`}
        checked={selected}
        onChange={(event) => onSelect("shiftKey" in event.nativeEvent && event.nativeEvent.shiftKey === true)}
      />
      <button
        type="button"
        className="doc-tile-open"
        aria-label={`Open ${document.originalName}`}
        onClick={clickCard}
      >
        <span className="doc-tile-thumb">
          {isImage ? (
            <Thumbnail call={call} document={document} limiter={limiter} tileRef={tileRef} />
          ) : (
            <span className="doc-tile-placeholder">{TYPE_LABEL[document.fileType]}</span>
          )}
        </span>
        <span className="doc-tile-name">{document.originalName}</span>
      </button>
      {confirming ? (
        <span className="doc-tile-confirm" role="group" aria-label="Confirm delete">
          <span>Delete this document and its links?</span>
          <button type="button" className="btn-small ghost" onClick={onDelete}>
            Yes, delete
          </button>
          <button type="button" className="btn-ghost" onClick={onCancelDelete}>
            Cancel
          </button>
        </span>
      ) : (
        <span className="doc-tile-actions">
          <button type="button" className="btn-ghost" onClick={onEditLinks}>
            Link to…
          </button>
          <button type="button" className="btn-ghost" onClick={onAskDelete}>
            Delete
          </button>
        </span>
      )}
    </li>
  );
}
