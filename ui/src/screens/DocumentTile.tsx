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
  isEvidence: boolean;
  limiter: LoadLimiter;
  highlighted: boolean;
  selected: boolean;
  selecting: boolean;
  onOpen: () => void;
  onSelect: (range: boolean) => void;
}

export function DocumentTile({
  call,
  document,
  isEvidence,
  limiter,
  highlighted,
  selected,
  selecting,
  onOpen,
  onSelect,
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
          {isImage && <span className="doc-tile-badge">{TYPE_LABEL.image}</span>}
        </span>
        <span className="doc-tile-name">{document.originalName}</span>
        <span className="doc-tile-links">
          {isEvidence && <span className="doc-tile-evidence">Evidence</span>}
          {document.links.length === 0 && !isEvidence && <span className="doc-tile-unlinked">Unlinked</span>}
          {document.links.map((link) => (
            <span key={`${link.kind}:${link.id}`} className="doc-tile-link">
              {link.label}
            </span>
          ))}
        </span>
      </button>
    </li>
  );
}
