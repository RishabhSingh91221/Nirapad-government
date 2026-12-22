import { useEffect, useRef, useState, type ReactNode } from "react";
import { api, type CatalogueSearchResponse } from "../api/endpoints";
import { useI18n } from "../i18n";
import { useAction } from "./ui";

export type ShellFilters = {
  geography: string;
  period: string;
  source: string;
  status: string;
};

export function UniversalFilters() {
  const { t } = useI18n();
  const [filters, setFilters] = useState<ShellFilters>({
    geography: "",
    period: "",
    source: "",
    status: "",
  });

  function update(key: keyof ShellFilters, value: string) {
    setFilters((current) => ({ ...current, [key]: value }));
  }

  return (
    <details className="universal-filters">
      <summary>{t("shell.filters")}</summary>
      <div className="form-row">
        <label className="field">
          <span className="field-label">{t("shell.geography")}</span>
          <input value={filters.geography} onChange={(e) => update("geography", e.target.value)} />
        </label>
        <label className="field">
          <span className="field-label">{t("shell.period")}</span>
          <input value={filters.period} onChange={(e) => update("period", e.target.value)} />
        </label>
        <label className="field">
          <span className="field-label">{t("shell.source")}</span>
          <input value={filters.source} onChange={(e) => update("source", e.target.value)} />
        </label>
        <label className="field">
          <span className="field-label">{t("shell.status")}</span>
          <input value={filters.status} onChange={(e) => update("status", e.target.value)} />
        </label>
      </div>
    </details>
  );
}

export function CommandPalette({ children }: { children?: ReactNode }) {
  const { t } = useI18n();
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const input = useRef<HTMLInputElement>(null);
  const commandButton = useRef<HTMLButtonElement>(null);
  const palette = useRef<HTMLDivElement>(null);
  const wasOpen = useRef(false);
  const search = useAction<CatalogueSearchResponse>();

  useEffect(() => {
    function onKeyDown(event: KeyboardEvent) {
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "k") {
        event.preventDefault();
        setOpen(true);
      }
      if (event.key === "Escape" && open) setOpen(false);
      if (event.key === "Tab" && open) {
        const focusable = palette.current?.querySelectorAll<HTMLElement>(
          'button:not([disabled]), input:not([disabled]), [href], [tabindex]:not([tabindex="-1"])',
        );
        if (!focusable?.length) {
          event.preventDefault();
          return;
        }
        const first = focusable[0];
        const last = focusable[focusable.length - 1];
        if (event.shiftKey && (document.activeElement === first || !palette.current?.contains(document.activeElement))) {
          event.preventDefault();
          last.focus();
        } else if (!event.shiftKey && (document.activeElement === last || !palette.current?.contains(document.activeElement))) {
          event.preventDefault();
          first.focus();
        }
      }
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [open]);

  useEffect(() => {
    if (open) {
      wasOpen.current = true;
      input.current?.focus();
    } else if (wasOpen.current) {
      wasOpen.current = false;
      commandButton.current?.focus();
    }
  }, [open]);

  async function runSearch(value: string) {
    setQuery(value);
    if (value.trim().length >= 2) await search.run(() => api.catalogueSearch(value.trim()));
  }

  return (
    <>
      <button ref={commandButton} type="button" className="btn command-button" onClick={() => setOpen(true)}>
        {t("shell.command")} <kbd>Ctrl K</kbd>
      </button>
      {open && (
        <div
          className="command-backdrop"
          role="dialog"
          aria-modal="true"
          aria-labelledby="command-palette-title"
          onMouseDown={(event) => {
            if (event.target === event.currentTarget) setOpen(false);
          }}
        >
          <div className="command-palette" ref={palette}>
            <form onSubmit={(event) => { event.preventDefault(); void runSearch(query); }}>
              <label className="field">
                <span className="field-label" id="command-palette-title">{t("shell.search")}</span>
                <input
                  ref={input}
                  type="search"
                  value={query}
                  onChange={(event) => void runSearch(event.target.value)}
                  placeholder={t("shell.searchPlaceholder")}
                />
              </label>
            </form>
            {search.result?.hits.length ? (
              <div role="list" aria-label={t("shell.search")}>
                {search.result.hits.map((hit) => (
                  <div className="command-result" role="listitem" key={`${hit.kind}:${hit.code}`}>
                    <strong>{hit.code}</strong>
                    <span>{hit.label}</span>
                  </div>
                ))}
              </div>
            ) : search.result && (
              <p className="muted" role="status" aria-live="polite">{t("shell.noResults")}</p>
            )}
            <button type="button" className="btn" onClick={() => setOpen(false)}>{t("shell.close")}</button>
            {children}
          </div>
        </div>
      )}
    </>
  );
}
