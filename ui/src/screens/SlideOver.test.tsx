import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { useState } from "react";
import { afterEach, expect, test, vi } from "vitest";
import { reportUserActivity } from "../activity";
import { SlideOver } from "./SlideOver";

afterEach(cleanup);

interface NoteFormProps {
  save: (note: string) => Promise<void>;
  onClose: () => void;
  onChange?: (note: string) => void;
}

function NoteForm({ save, onClose, onChange }: NoteFormProps) {
  const [note, setNote] = useState("");
  return (
    <form
      className="slide-over-form"
      onSubmit={(event) => {
        event.preventDefault();
        void save(note);
      }}
    >
      <label className="span2">
        Note
        <input
          value={note}
          onChange={(event) => {
            setNote(event.target.value);
            onChange?.(event.target.value);
          }}
        />
      </label>
      <label>
        Kind
        <select defaultValue="a">
          <option value="a">A</option>
        </select>
      </label>
      <footer className="slide-over-foot span2">
        <button type="button" className="btn-secondary" onClick={onClose}>
          Cancel
        </button>
        <button type="submit" className="btn-primary">
          Save
        </button>
      </footer>
    </form>
  );
}

function Harness({ save, onClose }: { save: (note: string) => Promise<void>; onClose: () => void }) {
  const [open, setOpen] = useState(true);
  const [refusal, setRefusal] = useState<string | null>(null);
  const close = () => {
    onClose();
    setOpen(false);
  };
  const trySave = async (note: string) => {
    try {
      await save(note);
      close();
    } catch (error) {
      setRefusal(String(error));
    }
  };
  if (!open) return null;
  return (
    <SlideOver title="Edit note" onClose={close} refusal={refusal}>
      <NoteForm save={trySave} onClose={close} />
    </SlideOver>
  );
}

function renderPanel(onClose = vi.fn(), onChange?: (note: string) => void) {
  const view = render(
    <SlideOver title="Edit note" onClose={onClose}>
      <NoteForm save={() => Promise.resolve()} onClose={onClose} onChange={onChange} />
    </SlideOver>,
  );
  return { ...view, onClose };
}

function scrim() {
  const parent = screen.getByRole("dialog").parentElement;
  if (!parent) throw new Error("dialog has no scrim");
  return parent;
}

test("Escape closes the panel", () => {
  const { onClose } = renderPanel();
  fireEvent.keyDown(window, { key: "Escape" });
  expect(onClose).toHaveBeenCalledTimes(1);
});

test("Escape typed in a field closes the panel after keeping earlier keystrokes", () => {
  let latest = "";
  let noteAtClose: string | null = null;
  const onClose = vi.fn(() => {
    noteAtClose = latest;
  });
  renderPanel(onClose, (note) => {
    latest = note;
  });
  const field = screen.getByRole("textbox", { name: "Note" });
  fireEvent.change(field, { target: { value: "Paint hall" } });
  fireEvent.keyDown(field, { key: "Escape" });
  expect(onClose).toHaveBeenCalledTimes(1);
  expect(noteAtClose).toBe("Paint hall");
  expect(field).toHaveProperty("value", "Paint hall");
});

test("other keys do not close the panel", () => {
  const { onClose } = renderPanel();
  fireEvent.keyDown(screen.getByRole("textbox", { name: "Note" }), { key: "Enter" });
  expect(onClose).not.toHaveBeenCalled();
});

test("a scrim click closes the panel", () => {
  const { onClose } = renderPanel();
  fireEvent.click(scrim());
  expect(onClose).toHaveBeenCalledTimes(1);
});

test("clicks inside the panel do not close it", () => {
  const { onClose } = renderPanel();
  fireEvent.click(screen.getByRole("textbox", { name: "Note" }));
  fireEvent.click(screen.getByRole("dialog"));
  expect(onClose).not.toHaveBeenCalled();
});

test("the close button closes the panel", () => {
  const { onClose } = renderPanel();
  const close = screen.getByRole("button", { name: "Close panel" });
  expect(close).toHaveProperty("type", "button");
  fireEvent.click(close);
  expect(onClose).toHaveBeenCalledTimes(1);
});

test("the form's Cancel closes the panel", () => {
  const { onClose } = renderPanel();
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  expect(onClose).toHaveBeenCalledTimes(1);
});

test("Escape after unmount does nothing", () => {
  const { onClose, unmount } = renderPanel();
  unmount();
  fireEvent.keyDown(window, { key: "Escape" });
  expect(onClose).not.toHaveBeenCalled();
});

test("a refused save shows the refusal and keeps the panel open", async () => {
  const onClose = vi.fn();
  render(<Harness save={() => Promise.reject("That note is too long.")} onClose={onClose} />);
  await act(async () => {
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
  });
  const dialog = screen.getByRole("dialog", { name: "Edit note" });
  expect(within(dialog).getByRole("alert").textContent).toBe("That note is too long.");
  expect(onClose).not.toHaveBeenCalled();
});

test("a successful save closes the panel", async () => {
  const onClose = vi.fn();
  render(<Harness save={() => Promise.resolve()} onClose={onClose} />);
  await act(async () => {
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
  });
  expect(onClose).toHaveBeenCalledTimes(1);
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("the dialog is modal and named by its title", () => {
  renderPanel();
  const dialog = screen.getByRole("dialog", { name: "Edit note" });
  expect(dialog.getAttribute("aria-modal")).toBe("true");
  const titleId = dialog.getAttribute("aria-labelledby");
  expect(titleId).not.toBe("");
  expect(document.getElementById(titleId ?? "")?.tagName).toBe("H2");
});

test("two panels get different title ids", () => {
  render(
    <>
      <SlideOver title="First" onClose={vi.fn()}>
        <input aria-label="a" />
      </SlideOver>
      <SlideOver title="Second" onClose={vi.fn()}>
        <input aria-label="b" />
      </SlideOver>
    </>,
  );
  expect(screen.getByRole("dialog", { name: "First" })).toBeTruthy();
  expect(screen.getByRole("dialog", { name: "Second" })).toBeTruthy();
});

test("the first field is focused on open", () => {
  renderPanel();
  expect(document.activeElement).toBe(screen.getByRole("textbox", { name: "Note" }));
});

test("a select is focused when it is the first field", () => {
  render(
    <SlideOver title="Draft lease" onClose={vi.fn()}>
      <form className="slide-over-form">
        <select aria-label="Unit" defaultValue="1">
          <option value="1">Flat 1</option>
        </select>
        <input aria-label="Rent" />
      </form>
    </SlideOver>,
  );
  expect(document.activeElement).toBe(screen.getByRole("combobox", { name: "Unit" }));
});

test("no alert renders without a refusal", () => {
  renderPanel();
  expect(within(screen.getByRole("dialog")).queryByRole("alert")).toBeNull();
});

test("Escape in the panel still reaches activity reporting", () => {
  const report = vi.fn();
  const stop = reportUserActivity(report);
  try {
    const { onClose } = renderPanel();
    fireEvent.keyDown(screen.getByRole("textbox", { name: "Note" }), { key: "Escape" });
    expect(onClose).toHaveBeenCalledTimes(1);
    expect(report).toHaveBeenCalledTimes(1);
  } finally {
    stop();
  }
});

test("unmounting the owner removes the dialog from the document", () => {
  function Owner() {
    return (
      <main>
        <SlideOver title="Edit note" onClose={vi.fn()}>
          <input aria-label="Note" />
        </SlideOver>
      </main>
    );
  }
  const { unmount } = render(<Owner />);
  expect(document.body.querySelector('[role="dialog"]')).not.toBeNull();
  unmount();
  expect(document.body.querySelector('[role="dialog"]')).toBeNull();
});
