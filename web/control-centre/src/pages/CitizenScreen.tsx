import { useEffect, useState, type FormEvent } from "react";
import { api, type RecommendationResponse } from "../api/endpoints";
import { useAccountId } from "../auth/SessionContext";
import { useI18n } from "../i18n";
import { ActionStatus, Card, Field, Notice, useAction } from "../components/ui";

export function CitizenScreen() {
  const { t } = useI18n();
  const accountId = useAccountId();
  const [unitId, setUnitId] = useState("");
  const [category, setCategory] = useState("");
  const [body, setBody] = useState("");
  const [day, setDay] = useState("");
  const submit = useAction<RecommendationResponse>();
  const mine = useAction<RecommendationResponse[]>();

  useEffect(() => {
    void mine.run(() => api.myRecommendations(accountId));
    // Load once when the screen opens.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [accountId]);

  async function onSubmit(e: FormEvent) {
    e.preventDefault();
    const created = await submit.run(() =>
      api.submitRecommendation({
        user_id: accountId,
        unit_id: Number(unitId),
        category: category.trim(),
        body: body.trim(),
        day: Number(day),
      })
    );
    if (created) {
      setUnitId("");
      setCategory("");
      setBody("");
      setDay("");
      void mine.run(() => api.myRecommendations(accountId));
    }
  }

  return (
    <div className="stack">
      <Card title="citizen.submitTitle">
        <p className="muted">{t("citizen.submitHelp")}</p>
        <form onSubmit={onSubmit} className="stack">
          <Field label="field.unitId">
            <input inputMode="numeric" value={unitId} onChange={(e) => setUnitId(e.target.value)} required />
          </Field>
          <Field label="citizen.category">
            <input value={category} onChange={(e) => setCategory(e.target.value)} maxLength={64} required />
          </Field>
          <Field label="citizen.body">
            <textarea value={body} onChange={(e) => setBody(e.target.value)} rows={4} required />
          </Field>
          <Field label="field.day">
            <input inputMode="numeric" value={day} onChange={(e) => setDay(e.target.value)} required />
          </Field>
          <ActionStatus action={submit} />
          {submit.result && <Notice tone="ok">{t("citizen.submitted")}</Notice>}
          <button type="submit" className="btn btn-primary" disabled={submit.busy}>
            {t("citizen.submitSubmit")}
          </button>
        </form>
      </Card>

      <Card title="citizen.listTitle">
        <ActionStatus action={mine} />
        {mine.result && mine.result.length === 0 && <p className="muted">{t("citizen.empty")}</p>}
        {mine.result && mine.result.length > 0 && (
          <ul className="list">
            {mine.result.map((r) => (
              <li key={r.id}>
                <strong>{r.category}</strong> · {t("field.unitId")} {r.unit_id}
                <div className="muted">
                  {r.decision
                    ? t(r.decision === "accepted" ? "value.decision.accepted" : "value.decision.rejected")
                    : t("citizen.awaitingReview")}
                  {r.review_priority && ` · ${t("citizen.priority")}`}
                </div>
              </li>
            ))}
          </ul>
        )}
      </Card>
    </div>
  );
}
