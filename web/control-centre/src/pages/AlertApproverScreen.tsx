import { useState, type FormEvent } from "react";
import { api, type AlertResponse, type HazardLevel } from "../api/endpoints";
import { ALERT_STATE_KEY, HAZARD_KEY, HAZARD_LEVELS, labelOf } from "../domain";
import { STEP_UP } from "../roles";
import { useI18n } from "../i18n";
import { ActionStatus, Card, Facts, Field, Notice, useAction } from "../components/ui";

/**
 * Shadow only. Approving or rejecting records a decision in the shadow ledger. No
 * screen, API route or job in Phase 0 sends an alert to anyone.
 */
export function AlertApproverScreen() {
  const { t } = useI18n();
  const [unitId, setUnitId] = useState("");
  const [level, setLevel] = useState<HazardLevel>("WATCH");
  const create = useAction<AlertResponse>();

  const [alertId, setAlertId] = useState("");
  const [reason, setReason] = useState("");
  const load = useAction<AlertResponse>();
  const decide = useAction<AlertResponse>();

  async function onCreate(e: FormEvent) {
    e.preventDefault();
    await create.run(() => api.createAlert({ unit_id: Number(unitId), level }));
  }

  async function onLoad(e: FormEvent) {
    e.preventDefault();
    await load.run(() => api.alert(Number(alertId)));
  }

  const current = decide.result ?? load.result;

  return (
    <div className="stack">
      <Notice tone="info">{t("aa.shadowNote")}</Notice>

      <Card title="aa.createTitle">
        <form onSubmit={onCreate} className="stack">
          <Field label="field.unitId">
            <input inputMode="numeric" value={unitId} onChange={(e) => setUnitId(e.target.value)} required />
          </Field>
          <Field label="field.level">
            <select value={level} onChange={(e) => setLevel(e.target.value as HazardLevel)}>
              {HAZARD_LEVELS.map((l) => (
                <option key={l} value={l}>
                  {t(HAZARD_KEY[l])}
                </option>
              ))}
            </select>
          </Field>
          <ActionStatus action={create} />
          {create.result && <Facts rows={[["field.alertId", create.result.id], ["field.alertState", t(labelOf(ALERT_STATE_KEY, create.result.state))]]} />}
          <button type="submit" className="btn" disabled={create.busy}>{t("aa.createSubmit")}</button>
        </form>
      </Card>

      <Card title="aa.reviewTitle">
        <form onSubmit={onLoad} className="form-row">
          <Field label="field.alertId">
            <input inputMode="numeric" value={alertId} onChange={(e) => setAlertId(e.target.value)} required />
          </Field>
          <button type="submit" className="btn" disabled={load.busy}>{t("common.lookup")}</button>
        </form>
        <ActionStatus action={load} />
        {current && (
          <>
            <Facts
              rows={[
                ["field.alertId", current.id],
                ["field.unitId", current.unit_id],
                ["field.level", t(HAZARD_KEY[current.level])],
                ["field.alertState", t(labelOf(ALERT_STATE_KEY, current.state))],
              ]}
            />
            <Field label="field.reason">
              <input value={reason} onChange={(e) => setReason(e.target.value)} maxLength={300} />
            </Field>
            <div className="form-row">
              <button
                type="button"
                className="btn btn-primary"
                disabled={decide.busy}
                onClick={() => void decide.run(() => api.approveAlert(current.id), STEP_UP.alertApprove)}
              >
                {t("alerts.approve")}
              </button>
              <button
                type="button"
                className="btn"
                disabled={decide.busy}
                onClick={() => void decide.run(() => api.rejectAlert(current.id, reason.trim()), STEP_UP.alertReject)}
              >
                {t("alerts.reject")}
              </button>
            </div>
            <ActionStatus action={decide} />
          </>
        )}
      </Card>
    </div>
  );
}
