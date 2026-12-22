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
  const search = useAction<CatalogueSearchResponse>();

  useEffect(() => {
    function onKeyDown(event: KeyboardEvent) {
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "k") {
        event.preventDefault();
        setOpen(true);
      }
      if (event.key === "Escape") setOpen(false);
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  useEffect(() => {
    if (open) input.current?.focus();
  }, [open]);

  async function runSearch(value: string) {
    setQuery(value);
    if (value.trim().length >= 2) await search.run(() => api.catalogueSearch(value.trim()));
  }

  return (
    <>
      <button type="button" className="btn command-button" onClick={() => setOpen(true)}>
        {t("shell.command")} <kbd>Ctrl K</kbd>
      </button>
      {open && (
        <div className="command-backdrop" role="dialog" aria-modal="true" aria-label={t("shell.command")}>
          <div className="command-palette">
            <form onSubmit={(event) => { event.preventDefault(); void runSearch(query); }}>
              <label className="field">
                <span className="field-label">{t("shell.search")}</span>
                <input
                  ref={input}
                  value={query}
                  onChange={(event) => void runSearch(event.target.value)}
                  placeholder={t("shell.searchPlaceholder")}
                />
              </label>
            </form>
            {search.result?.hits.map((hit) => (
              <div className="command-result" key={`${hit.kind}:${hit.code}`}>
                <strong>{hit.code}</strong>
                <span>{hit.label}</span>
              </div>
            ))}
            {search.result?.hits.length === 0 && <p className="muted">{t("shell.noResults")}</p>}
            <button type="button" className="btn" onClick={() => setOpen(false)}>{t("shell.close")}</button>
            {children}
          </div>
        </div>
      )}
    </>
  );
}
