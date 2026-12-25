import { useCallback, useEffect, useState } from "react";
import { errorMessage, type ExpenseCategoryRowDto } from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { BulkDeleteConfirm } from "./BulkDeleteConfirm";
import { ExpenseCategoryForm } from "./ExpenseCategoryForm";

interface ExpenseCategoriesSectionProps {
  call: Call;
}

type Panel = { kind: "add" } | { kind: "rename"; category: ExpenseCategoryRowDto };

export function ExpenseCategoriesSection({ call }: ExpenseCategoriesSectionProps) {
  const [categories, setCategories] = useState<ExpenseCategoryRowDto[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [panel, setPanel] = useState<Panel | null>(null);
  const [deleting, setDeleting] = useState<number | null>(null);
  const [busy, setBusy] = useState(false);

  const reload = useCallback(async () => {
    try {
      setCategories(await call("list_expense_categories"));
    } catch (failure) {
      setError(errorMessage(failure));
    }
  }, [call]);

  useEffect(() => {
    void reload();
  }, [reload]);

  const open = (next: Panel) => {
    setError(null);
    setPanel(next);
  };

  const cancelDelete = () => {
    setError(null);
    setDeleting(null);
  };

  const saved = async () => {
    setPanel(null);
    setError(null);
    await reload();
  };

  const remove = async (categoryId: number) => {
    setBusy(true);
    setError(null);
    try {
      await call("delete_expense_category", { categoryId });
    } catch (failure) {
      setError(errorMessage(failure));
    }
    setDeleting(null);
    setBusy(false);
    await reload();
  };

  return (
    <section className="card settings-section" aria-labelledby="categories-title">
      <div className="settings-categories-head">
        <h2 id="categories-title">Expense categories</h2>
        <button type="button" className="btn-secondary" onClick={() => open({ kind: "add" })}>
          Add category
        </button>
      </div>
      <p className="form-lead">
        Every Expense has one category. The nine built-in categories can be renamed but not deleted, and a
        category an Expense uses cannot be deleted.
      </p>
      {error && (
        <p className="settings-error" role="alert">
          {error}
        </p>
      )}
      {categories === null ? (
        !error && <p>Loading…</p>
      ) : (
        <table className="table" aria-label="Expense categories">
          <tbody>
            {categories.map((category) => (
              <tr key={category.id}>
                <td className="strong">{category.name}</td>
                <td className="muted">{category.builtIn ? "Built-in" : category.inUse ? "In use" : ""}</td>
                <td className="num">
                  {deleting === category.id ? (
                    <BulkDeleteConfirm
                      count={1}
                      busy={busy}
                      question={`Delete the category ${category.name}?`}
                      onYes={() => void remove(category.id)}
                      onCancel={cancelDelete}
                    />
                  ) : (
                    <>
                      <button
                        type="button"
                        className="btn-ghost"
                        aria-label={`Rename category ${category.name}`}
                        onClick={() => open({ kind: "rename", category })}
                      >
                        Rename
                      </button>
                      {!category.builtIn && !category.inUse && (
                        <button
                          type="button"
                          className="btn-ghost"
                          aria-label={`Delete category ${category.name}`}
                          onClick={() => {
                            setError(null);
                            setDeleting(category.id);
                          }}
                        >
                          Delete
                        </button>
                      )}
                    </>
                  )}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      {panel && (
        <ExpenseCategoryForm
          key={panel.kind === "rename" ? panel.category.id : "new"}
          call={call}
          category={panel.kind === "rename" ? panel.category : null}
          onSaved={() => void saved()}
          onClose={() => setPanel(null)}
        />
      )}
    </section>
  );
}
