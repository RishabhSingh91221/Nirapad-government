import { useState, type FormEvent } from "react";
import { api, type BreakGlassRequestResponse } from "../api/endpoints";
import { useI18n } from "../i18n";
import { ActionStatus, Card, Facts, Field, useAction } from "../components/ui";

/** Break-glass request. A super-administrator holds no standing access; another administrator
 *  must approve this request with a passkey before anything changes. */
export function BreakGlassScreen() {
  const { t } = useI18n();
  const [reason, setReason] = useState("");
  const request = useAction<BreakGlassRequestResponse>();

  async function onSubmit(e: FormEvent) {
    e.preventDefault();
    await request.run(() => api.requestBreakGlass(reason.trim()));
  }

  return (
    <Card title="bg.requestTitle">
      <form onSubmit={onSubmit} className="stack">
        <p className="muted">{t("bg.help")}</p>
        <Field label="field.breakGlassReason">
          <textarea value={reason} onChange={(e) => setReason(e.target.value)} minLength={10} maxLength={1000} required />
        </Field>
        <ActionStatus action={request} />
        {request.result && (
          <Facts
            rows={[
              ["field.requestId", request.result.request_id],
              ["field.status", request.result.status],
            ]}
          />
        )}
        <button type="submit" className="btn btn-primary" disabled={request.busy}>
          {t("bg.submit")}
        </button>
      </form>
    </Card>
  );
}
