import { useEffect, useState, type FormEvent } from "react";
import {
  changesApi,
  killSwitchApi,
  type ChangeRecord,
  type ChangeResponse,
  type ChangeRisk,
  type ChangeState,
  type KillScope,
  type KillStop,
  type KillStopsResponse,
} from "../api/governance";
import { useI18n, type MessageKey } from "../i18n";
import { STEP_UP } from "../roles";
import { ActionStatus, Field, Facts, Notice, useAction } from "./ui";

const STATE_KEY: Record<ChangeState, MessageKey> = {
  proposed: "ch.state.proposed",
  approved: "ch.state.approved",
  scheduled: "ch.state.scheduled",
  applied: "ch.state.applied",
  verified: "ch.state.verified",
  rolled_back: "ch.state.rolled_back",
  rejected: "ch.state.rejected",
  expired: "ch.state.expired",
};

const RISK_KEY: Record<ChangeRisk, MessageKey> = {
  low: "ch.risk.low",
  standard: "ch.risk.standard",
  high: "ch.risk.high",
};

const SCOPE_KEY: Record<KillScope, MessageKey> = {
  global: "ks.scope.global",
  component: "ks.scope.component",
  dataset: "ks.scope.dataset",
  unit: "ks.scope.unit",
  device: "ks.scope.device",
};

/**
 * Change requests (/v1/changes/*). Reads use GET /v1/changes/:id. Every action calls the
 * matching POST route and carries its step-up action, so the server decides whether the
 * caller may act. A "Sign in again" or step-up refusal is shown from the server's code.
 */
export function ChangeRequests() {
  const { t } = useI18n();
  const [idText, setIdText] = useState("");
  const [risk, setRisk] = useState<ChangeRisk>("low");
  const [windowDays, setWindowDays] = useState("7");
  const [scheduleAt, setScheduleAt] = useState("");
  const [loaded, setLoaded] = useState<ChangeRecord | null>(null);

  const propose = useAction<{ id: number }>();
  const load = useAction<ChangeResponse>();
  const act = useAction<ChangeResponse>();

  const apply = (res: ChangeResponse | undefined) => {
    if (res) setLoaded(res.change);
  };

  const id = Number(idText);
  const canAct = loaded !== null;

  return (
    <div className="stack">
      <form
        className="form-row"
        onSubmit={(e: FormEvent) => {
          e.preventDefault();
          void load.run(() => changesApi.get(id)).then(apply);
        }}
      >
        <Field label="ch.idLabel">
          <input inputMode="numeric" value={idText} onChange={(e) => setIdText(e.target.value)} required />
        </Field>
        <button type="submit" className="btn" disabled={load.busy}>{t("ch.load")}</button>
      </form>
      <ActionStatus action={load} />

      {loaded && (
        <div className="stack">
          <Facts
            rows={[
              ["field.id", loaded.id],
              ["ch.requester", loaded.requester],
              ["ch.riskLabel", t(RISK_KEY[loaded.risk])],
              ["field.status", t(STATE_KEY[loaded.state])],
              ["ch.approvers", loaded.approvers.length],
              ["ch.scheduledAt", loaded.scheduled_at],
              ["ch.lastVerify", loaded.last_verify_ok === null ? null : t(loaded.last_verify_ok ? "ch.verifyOk" : "ch.verifyFail")],
            ]}
          />
          <div className="form-row">
            <button type="button" className="btn" disabled={!canAct || act.busy}
              onClick={() => void act.run(() => changesApi.approve(loaded.id), STEP_UP.changeApprove).then(apply)}>
              {t("ch.approve")}
            </button>
            <button type="button" className="btn" disabled={!canAct || act.busy}
              onClick={() => void act.run(() => changesApi.reject(loaded.id), STEP_UP.changeReject).then(apply)}>
              {t("ch.reject")}
            </button>
            <button type="button" className="btn" disabled={!canAct || act.busy}
              onClick={() => void act.run(() => changesApi.verify(loaded.id, true)).then(apply)}>
              {t("ch.verifyPass")}
            </button>
            <button type="button" className="btn" disabled={!canAct || act.busy}
              onClick={() => void act.run(() => changesApi.apply(loaded.id), STEP_UP.changeApply).then(apply)}>
              {t("ch.apply")}
            </button>
            <button type="button" className="btn" disabled={!canAct || act.busy}
              onClick={() => void act.run(() => changesApi.rollback(loaded.id), STEP_UP.changeRollback).then(apply)}>
              {t("ch.rollback")}
            </button>
          </div>
          <form
            className="form-row"
            onSubmit={(e: FormEvent) => {
              e.preventDefault();
              void act.run(() => changesApi.schedule(loaded.id, Number(scheduleAt)), STEP_UP.changeSchedule).then(apply);
            }}
          >
            <Field label="ch.scheduleAt">
              <input inputMode="numeric" value={scheduleAt} onChange={(e) => setScheduleAt(e.target.value)} required />
            </Field>
            <button type="submit" className="btn" disabled={!canAct || act.busy}>{t("ch.schedule")}</button>
          </form>
          <ActionStatus action={act} />
          <h3>{t("ch.history")}</h3>
          <ol className="history">
            {loaded.history.map((h, i) => (
              <li key={`${h.at}-${i}`}>
                {t(STATE_KEY[h.state])} · {t("ch.actor")} {h.actor} · {h.at}
              </li>
            ))}
          </ol>
        </div>
      )}

      <form
        className="form-row"
        onSubmit={(e: FormEvent) => {
          e.preventDefault();
          void propose.run(() =>
            changesApi.propose(risk, windowDays === "" ? undefined : Number(windowDays))
          ).then((res) => {
            if (res) setIdText(String(res.id));
          });
        }}
      >
        <Field label="ch.risk">
          <select value={risk} onChange={(e) => setRisk(e.target.value as ChangeRisk)}>
            {(Object.keys(RISK_KEY) as ChangeRisk[]).map((r) => (
              <option key={r} value={r}>{t(RISK_KEY[r])}</option>
            ))}
          </select>
        </Field>
        <Field label="ch.windowDays">
          <input inputMode="numeric" value={windowDays} onChange={(e) => setWindowDays(e.target.value)} />
        </Field>
        <button type="submit" className="btn" disabled={propose.busy}>{t("ch.proposeSubmit")}</button>
      </form>
      <ActionStatus action={propose} />
      {propose.result && <Notice tone="ok">{t("ch.proposed", { id: propose.result.id })}</Notice>}
    </div>
  );
}

/** Kill switch and scoped stops (/v1/killswitch). Engage and lift need step-up. */
export function KillSwitch() {
  const { t } = useI18n();
  const list = useAction<KillStopsResponse>();
  const engage = useAction<{ id: number }>();
  const lift = useAction<{ id: number }>();
  const [scope, setScope] = useState<KillScope>("global");
  const [component, setComponent] = useState("");
  const [targetId, setTargetId] = useState("");
  const [reason, setReason] = useState("");
  const [liftId, setLiftId] = useState("");

  const refresh = () => void list.run(() => killSwitchApi.list());
  useEffect(() => {
    refresh();
    // Load once when the screen opens.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const needsId = scope === "dataset" || scope === "unit" || scope === "device";
  const stops: KillStop[] = list.result?.stops ?? [];

  return (
    <div className="stack">
      <Notice tone="info">{t("ks.help")}</Notice>
      <form
        className="form-row"
        onSubmit={(e: FormEvent) => {
          e.preventDefault();
          void engage
            .run(
              () =>
                killSwitchApi.engage({
                  scope,
                  reason,
                  ...(scope === "component" ? { component } : {}),
                  ...(needsId ? { id: Number(targetId) } : {}),
                }),
              STEP_UP.killEngage
            )
            .then((res) => {
              if (res) refresh();
            });
        }}
      >
        <Field label="ks.scope">
          <select value={scope} onChange={(e) => setScope(e.target.value as KillScope)}>
            {(Object.keys(SCOPE_KEY) as KillScope[]).map((s) => (
              <option key={s} value={s}>{t(SCOPE_KEY[s])}</option>
            ))}
          </select>
        </Field>
        {scope === "component" && (
          <Field label="ks.component">
            <input value={component} onChange={(e) => setComponent(e.target.value)} required />
          </Field>
        )}
        {needsId && (
          <Field label="ks.targetId">
            <input inputMode="numeric" value={targetId} onChange={(e) => setTargetId(e.target.value)} required />
          </Field>
        )}
        <Field label="ks.reason">
          <input value={reason} onChange={(e) => setReason(e.target.value)} required />
        </Field>
        <button type="submit" className="btn" disabled={engage.busy}>{t("ks.engage")}</button>
      </form>
      <ActionStatus action={engage} />

      <form
        className="form-row"
        onSubmit={(e: FormEvent) => {
          e.preventDefault();
          void lift.run(() => killSwitchApi.lift(Number(liftId)), STEP_UP.killLift).then((res) => {
            if (res) refresh();
          });
        }}
      >
        <Field label="ks.stopId">
          <input inputMode="numeric" value={liftId} onChange={(e) => setLiftId(e.target.value)} required />
        </Field>
        <button type="submit" className="btn" disabled={lift.busy}>{t("ks.lift")}</button>
      </form>
      <ActionStatus action={lift} />

      <ActionStatus action={list} />
      {list.result && stops.length === 0 && <p className="muted">{t("ks.none")}</p>}
      {stops.length > 0 && (
        <table className="table">
          <thead>
            <tr>
              <th scope="col">{t("field.id")}</th>
              <th scope="col">{t("ks.scopeHeading")}</th>
              <th scope="col">{t("field.reason")}</th>
              <th scope="col">{t("ks.state")}</th>
            </tr>
          </thead>
          <tbody>
            {stops.map((s) => (
              <tr key={s.id}>
                <td>{s.id}</td>
                <td>{s.scope}</td>
                <td>{s.reason}</td>
                <td>{t(s.active ? "ks.active" : "ks.lifted")}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </div>
  );
}
