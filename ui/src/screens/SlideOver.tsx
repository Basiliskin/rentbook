import { useEffect, useId, useRef, type ReactNode } from "react";

interface SlideOverProps {
  title: string;
  onClose: () => void;
  refusal?: string | null;
  children: ReactNode;
}

const FIELD_SELECTOR = "input, select, textarea";

export function SlideOver({ title, onClose, refusal, children }: SlideOverProps) {
  const titleId = useId();
  const panelRef = useRef<HTMLElement>(null);
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") onCloseRef.current();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  useEffect(() => {
    panelRef.current?.querySelector<HTMLElement>(FIELD_SELECTOR)?.focus();
  }, []);

  return (
    <div className="slide-over-scrim" onClick={onClose}>
      <aside
        ref={panelRef}
        className="slide-over"
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        onClick={(event) => event.stopPropagation()}
      >
        <header className="slide-over-head">
          <h2 id={titleId}>{title}</h2>
          <button type="button" className="btn-ghost" aria-label="Close panel" onClick={onClose}>
            ✕
          </button>
        </header>
        {refusal && (
          <p role="alert" className="slide-over-refusal">
            {refusal}
          </p>
        )}
        {children}
      </aside>
    </div>
  );
}
