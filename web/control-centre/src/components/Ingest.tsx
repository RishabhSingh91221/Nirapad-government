import { useEffect, useState, type FormEvent } from "react";
import {
  ingestApi,
  type OntologyTerm,
  type SourceRecord,
  type SourcesResponse,
  type TermsResponse,
  type DependenciesResponse,
  type StatusResponse,
  type SourceHealth,
} from "../api/governance";
import { useI18n, type MessageKey } from "../i18n";
import { ActionStatus, Field, Notice, useAction } from "./ui";

const HEALTH_KEY: Record<SourceHealth, MessageKey> = {
  never_reported: "in.health.never_reported",
  healthy: "in.health.healthy",
  stale: "in.health.stale",
  failing: "in.health.failing",
};

/**
 * Acquisition sources (/v1/sources). Listing and reporting an outcome are open to data
 * stewards and domain administrators. Registering a source is refused by the server for any
 * other role, and the refusal is shown from its error code.
 */
export function SourcesPanel() {
  const { t } = useI18n();
  const list = useAction<SourcesResponse>();
  const register = useAction<SourceRecord>();
  const outcome = useAction<SourceRecord>();
  const [code, setCode] = useState("");
  const [kind, setKind] = useState("");
  const [staleAfter, setStaleAfter] = useState("86400");
  const [sourceId, setSourceId] = useState("");
  const [detail, setDetail] = useState("");

  const refresh = () => void list.run(() => ingestApi.sources());
  useEffect(() => {
    refresh();
    // Load once when the panel opens.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const rows = list.result?.sources ?? [];
  return (
    <div className="stack">
      <ActionStatus action={list} />
      {list.result && rows.length === 0 && <p className="muted">{t("in.noSources")}</p>}
      {rows.length > 0 && (
        <table className="table">
          <thead>
            <tr>
              <th scope="col">{t("field.id")}</th>
              <th scope="col">{t("field.code")}</th>
              <th scope="col">{t("in.kind")}</th>
              <th scope="col">{t("in.health")}</th>
              <th scope="col">{t("in.failures")}</th>
            </tr>
          </thead>
          <tbody>
            {rows.map((s) => (
              <tr key={s.id}>
                <td>{s.id}</td>
                <td>{s.code}</td>
                <td>{s.kind}</td>
                <td>{t(HEALTH_KEY[s.health])}</td>
                <td>{s.consecutive_failures}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}

      <form
        className="form-row"
        onSubmit={(e: FormEvent) => {
          e.preventDefault();
          void register
            .run(() => ingestApi.registerSource({ code, kind, stale_after_secs: Number(staleAfter) }))
            .then((res) => {
              if (res) refresh();
            });
        }}
      >
        <h3>{t("in.registerTitle")}</h3>
        <Field label="field.code">
          <input value={code} onChange={(e) => setCode(e.target.value)} required />
        </Field>
        <Field label="in.kind">
          <input value={kind} onChange={(e) => setKind(e.target.value)} required />
        </Field>
        <Field label="in.staleAfter">
          <input inputMode="numeric" value={staleAfter} onChange={(e) => setStaleAfter(e.target.value)} required />
        </Field>
        <button type="submit" className="btn" disabled={register.busy}>{t("in.registerSubmit")}</button>
      </form>
      <ActionStatus action={register} />

      <form
        className="form-row"
        onSubmit={(e: FormEvent) => {
          e.preventDefault();
          void outcome
            .run(() => ingestApi.reportOutcome(Number(sourceId), "success", detail))
            .then((res) => {
              if (res) refresh();
            });
        }}
      >
        <h3>{t("in.outcomeTitle")}</h3>
        <Field label="field.id">
          <input inputMode="numeric" value={sourceId} onChange={(e) => setSourceId(e.target.value)} required />
        </Field>
        <Field label="in.detail">
          <input value={detail} onChange={(e) => setDetail(e.target.value)} maxLength={500} required />
        </Field>
        <button type="submit" className="btn" disabled={outcome.busy}>{t("in.recordSuccess")}</button>
        <button
          type="button"
          className="btn"
          disabled={outcome.busy}
          onClick={() => void outcome.run(() => ingestApi.reportOutcome(Number(sourceId), "failure", detail)).then((res) => { if (res) refresh(); })}
        >
          {t("in.recordFailure")}
        </button>
      </form>
      <ActionStatus action={outcome} />
    </div>
  );
}

/** Ontology terms and dataset dependencies (/v1/ontology/terms, /v1/datasets/dependencies). */
export function MetadataPanel() {
  const { t } = useI18n();
  const terms = useAction<TermsResponse>();
  const deps = useAction<DependenciesResponse>();
  const addTerm = useAction<StatusResponse>();
  const addDep = useAction<StatusResponse>();
  const [code, setCode] = useState("");
  const [label, setLabel] = useState("");
  const [parent, setParent] = useState("");
  const [upstream, setUpstream] = useState("");
  const [downstream, setDownstream] = useState("");

  const refresh = () => {
    void terms.run(() => ingestApi.terms());
    void deps.run(() => ingestApi.dependencies());
  };
  useEffect(() => {
    refresh();
    // Load once when the panel opens.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const termRows: OntologyTerm[] = terms.result?.terms ?? [];
  const edges = deps.result?.edges ?? [];

  return (
    <div className="stack">
      <ActionStatus action={terms} />
      {termRows.length > 0 && (
        <table className="table">
          <thead>
            <tr>
              <th scope="col">{t("field.code")}</th>
              <th scope="col">{t("in.termLabel")}</th>
              <th scope="col">{t("in.parent")}</th>
            </tr>
          </thead>
          <tbody>
            {termRows.map((term) => (
              <tr key={term.code}>
                <td>{term.code}</td>
                <td>{term.label}</td>
                <td>{term.parent ?? "—"}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      <form
        className="form-row"
        onSubmit={(e: FormEvent) => {
          e.preventDefault();
          void addTerm
            .run(() =>
              ingestApi.addTerm({
                code,
                label,
                required_fields: [],
                ...(parent === "" ? {} : { parent }),
              })
            )
            .then((res) => {
              if (res) refresh();
            });
        }}
      >
        <h3>{t("in.addTermTitle")}</h3>
        <Field label="field.code">
          <input value={code} onChange={(e) => setCode(e.target.value)} required />
        </Field>
        <Field label="in.termLabel">
          <input value={label} onChange={(e) => setLabel(e.target.value)} required />
        </Field>
        <Field label="in.parent">
          <input value={parent} onChange={(e) => setParent(e.target.value)} />
        </Field>
        <button type="submit" className="btn" disabled={addTerm.busy}>{t("in.addTermSubmit")}</button>
      </form>
      <ActionStatus action={addTerm} />

      <ActionStatus action={deps} />
      {deps.result && edges.length === 0 && <p className="muted">{t("in.noEdges")}</p>}
      {edges.length > 0 && (
        <ul className="plain-list">
          {edges.map((edge) => (
            <li key={`${edge.upstream}->${edge.downstream}`}>
              {edge.upstream} → {edge.downstream}
            </li>
          ))}
        </ul>
      )}
      <form
        className="form-row"
        onSubmit={(e: FormEvent) => {
          e.preventDefault();
          void addDep.run(() => ingestApi.addDependency(upstream, downstream)).then((res) => {
            if (res) refresh();
          });
        }}
      >
        <h3>{t("in.addDepTitle")}</h3>
        <Field label="in.upstream">
          <input value={upstream} onChange={(e) => setUpstream(e.target.value)} required />
        </Field>
        <Field label="in.downstream">
          <input value={downstream} onChange={(e) => setDownstream(e.target.value)} required />
        </Field>
        <button type="submit" className="btn" disabled={addDep.busy}>{t("in.addDepSubmit")}</button>
      </form>
      <ActionStatus action={addDep} />
      {addDep.result && <Notice tone="ok">{t("in.recorded")}</Notice>}
    </div>
  );
}
