import { useEffect, useRef, useState, type FormEvent } from "react";
import { api, type TotpEnrolResponse } from "../api/endpoints";
import { ApiClientError } from "../api/client";
import { useSession } from "../auth/SessionContext";
import { useI18n } from "../i18n";
import { ActionStatus, Facts, Field, useAction } from "../components/ui";

/**
 * Privileged roles (admin, data_steward, model_steward, alert_approver) must pass TOTP
 * before any other route. The server answers mfa_required to a code check when no
 * authenticator is enrolled yet; this page then moves to enrolment.
 */
export function MfaPage() {
  const { t } = useI18n();
  const { session, completeMfa, switchToEnrolment } = useSession();
  const initialView = session.phase === "mfa" && session.mode === "enrol" ? "enrol" : "code";
  const [view, setView] = useState<"code" | "enrol">(initialView);
  const [code, setCode] = useState("");
  const [enrolment, setEnrolment] = useState<TotpEnrolResponse | null>(null);
  const enrolRequested = useRef(false);
  const check = useAction<{ status: string }>();
  const enrol = useAction<TotpEnrolResponse>();

  // Request the enrolment material once. A second request would replace the pending secret.
  useEffect(() => {
    if (view !== "enrol" || enrolRequested.current) return;
    enrolRequested.current = true;
    enrol.run(() => api.totpEnrol()).then((res) => {
      if (res) setEnrolment(res);
    });
  }, [view, enrol]);

  // An authenticator already confirmed for this account: use the code form instead.
  useEffect(() => {
    if (enrol.error === "error.conflict") setView("code");
  }, [enrol.error]);

  function moveToEnrolment() {
    switchToEnrolment();
    check.reset();
    setView("enrol");
  }

  async function submitCode(e: FormEvent) {
    e.preventDefault();
    const ok = await check.run(
      () => api.mfa(code.trim()),
      undefined,
      (err) => {
        if (err instanceof ApiClientError && err.code === "mfa_required") moveToEnrolment();
      }
    );
    if (ok) completeMfa();
  }

  async function submitEnrolmentCode(e: FormEvent) {
    e.preventDefault();
    const ok = await check.run(() => api.totpConfirm(code.trim()));
    if (ok) completeMfa();
  }

  return (
    <main className="narrow">
      <h1>{view === "enrol" ? t("mfa.enrolTitle") : t("mfa.title")}</h1>

      {view === "code" && (
        <form onSubmit={submitCode} className="card stack">
          <p className="muted">{t("mfa.codeHelp")}</p>
          <Field label="mfa.code">
            <input
              inputMode="numeric"
              autoComplete="one-time-code"
              value={code}
              onChange={(e) => setCode(e.target.value)}
              required
            />
          </Field>
          <ActionStatus action={check} />
          <button type="submit" className="btn btn-primary" disabled={check.busy}>
            {t("mfa.submit")}
          </button>
        </form>
      )}

      {view === "enrol" && (
        <div className="card stack">
          <p className="muted">{t("mfa.enrolHelp")}</p>
          <ActionStatus action={enrol} />
          {enrolment && (
            <Facts
              rows={[
                ["mfa.secret", enrolment.secret_base32],
                ["mfa.otpauth", enrolment.otpauth_url],
              ]}
            />
          )}
          <form onSubmit={submitEnrolmentCode} className="stack">
            <Field label="mfa.code">
              <input
                inputMode="numeric"
                autoComplete="one-time-code"
                value={code}
                onChange={(e) => setCode(e.target.value)}
                required
              />
            </Field>
            <ActionStatus action={check} />
            <button type="submit" className="btn btn-primary" disabled={!enrolment || check.busy}>
              {t("mfa.confirm")}
            </button>
          </form>
        </div>
      )}
    </main>
  );
}
