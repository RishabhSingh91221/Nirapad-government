import { useState, type FormEvent } from "react";
import { api, type AlertResponse, type VerifyResponse } from "../api/endpoints";
import { ALERT_STATE_KEY, HAZARD_KEY, labelOf } from "../domain";
import { STEP_UP } from "../roles";
import { useI18n } from "../i18n";
import { ActionStatus, Card, Facts, Field, useAction } from "../components/ui";
import { UnitLookup } from "../components/Lookups";
import { IncidentList, DriftChecks } from "../components/Operations";

export function AuditorScreen() {
  const { t } = useI18n();
  const verify = useAction<VerifyResponse>();

  const [alertId, setAlertId] = useState("");
  const alert = useAction<AlertResponse>();

  async function onAlert(e: FormEvent) {
    e.preventDefault();
    await alert.run(() => api.alert(Number(alertId)));
  }

  return (
    <div className="stack">
      <Card title="au.verifyTitle">
        <p className="muted">{t("au.verifyHelp")}</p>
        <button
          type="button"
          className="btn btn-primary"
          disabled={verify.busy}
          onClick={() => void verify.run(() => api.verifyAudit(), STEP_UP.auditVerify)}
        >
          {t("au.verifySubmit")}
        </button>
        <ActionStatus action={verify} />
        {verify.result && (
          <Facts
            rows={[
              ["field.chainValid", verify.result.valid],
              ["field.chainLength", verify.result.length],
            ]}
          />
        )}
      </Card>

      <Card title="au.alertTitle">
        <form onSubmit={onAlert} className="form-row">
          <Field label="field.alertId">
            <input inputMode="numeric" value={alertId} onChange={(e) => setAlertId(e.target.value)} required />
          </Field>
          <button type="submit" className="btn" disabled={alert.busy}>{t("common.lookup")}</button>
        </form>
        <ActionStatus action={alert} />
        {alert.result && (
          <Facts
            rows={[
              ["field.alertId", alert.result.id],
              ["field.unitId", alert.result.unit_id],
              ["field.level", t(HAZARD_KEY[alert.result.level])],
              ["field.alertState", t(labelOf(ALERT_STATE_KEY, alert.result.state))],
            ]}
          />
        )}
      </Card>

      <Card title="viewer.unitTitle">
        <UnitLookup />
      </Card>

      <Card title="au.incidentsTitle">
        <IncidentList />
      </Card>

      <Card title="au.driftTitle">
        <DriftChecks />
      </Card>
    </div>
  );
}
