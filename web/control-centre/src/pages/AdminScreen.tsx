import { useEffect, useState, type FormEvent } from "react";
import {
  api,
  type BreakGlassApproveResponse,
  type ErasureResponse,
  type IncidentResponse,
  type PasskeyListResponse,
  type ThresholdResponse,
  type VersionResponse,
  type PackageResponse,
} from "../api/endpoints";
import { IncidentList, DriftChecks } from "../components/Operations";
import { ChangeRequests, KillSwitch } from "../components/Governance";
import { MetadataPanel, SourcesPanel } from "../components/Ingest";
import { STEP_UP } from "../roles";
import { useI18n } from "../i18n";
import { ActionStatus, Card, Facts, Field, useAction } from "../components/ui";

export function AdminScreen() {
  const { t } = useI18n();

  const [thresholdId, setThresholdId] = useState("");
  const thresholds = useAction<ThresholdResponse>();

  const [version, setVersion] = useState("");
  const weights = useAction<VersionResponse>();

  const [packageId, setPackageId] = useState("");
  const publish = useAction<PackageResponse>();

  const [erasureUserId, setErasureUserId] = useState("");
  const erase = useAction<ErasureResponse>();

  const [breakGlassId, setBreakGlassId] = useState("");
  const breakGlass = useAction<BreakGlassApproveResponse>();

  const [closeId, setCloseId] = useState("");
  const [closeText, setCloseText] = useState("");
  const close = useAction<IncidentResponse>();

  const passkeys = useAction<PasskeyListResponse>();
  useEffect(() => {
    void passkeys.run(() => api.passkeys());
    // Load once when the screen opens.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  return (
    <div className="stack">
      <Card title="ad.thresholdTitle">
        <form
          className="form-row"
          onSubmit={(e: FormEvent) => {
            e.preventDefault();
            void thresholds.run(() => api.approveThresholds(Number(thresholdId)), STEP_UP.thresholdApprove);
          }}
        >
          <Field label="field.thresholdId">
            <input inputMode="numeric" value={thresholdId} onChange={(e) => setThresholdId(e.target.value)} required />
          </Field>
          <button type="submit" className="btn" disabled={thresholds.busy}>{t("ad.approve")}</button>
        </form>
        <ActionStatus action={thresholds} />
        {thresholds.result && <Facts rows={[["field.id", thresholds.result.id], ["field.status", thresholds.result.status]]} />}
      </Card>

      <Card title="ad.weightsTitle">
        <form
          className="form-row"
          onSubmit={(e: FormEvent) => {
            e.preventDefault();
            void weights.run(() => api.approveWeights(Number(version)), STEP_UP.weightsApprove);
          }}
        >
          <Field label="field.version">
            <input inputMode="numeric" value={version} onChange={(e) => setVersion(e.target.value)} required />
          </Field>
          <button type="submit" className="btn" disabled={weights.busy}>{t("ad.approve")}</button>
        </form>
        <ActionStatus action={weights} />
        {weights.result && <Facts rows={[["field.version", weights.result.version], ["field.status", weights.result.status]]} />}
      </Card>

      <Card title="ad.packageTitle">
        <form
          className="form-row"
          onSubmit={(e: FormEvent) => {
            e.preventDefault();
            void publish.run(() => api.publishPackage(Number(packageId)), STEP_UP.packagePublish);
          }}
        >
          <Field label="field.packageId">
            <input inputMode="numeric" value={packageId} onChange={(e) => setPackageId(e.target.value)} required />
          </Field>
          <button type="submit" className="btn" disabled={publish.busy}>{t("ad.publish")}</button>
        </form>
        <ActionStatus action={publish} />
        {publish.result && <Facts rows={[["field.packageCode", publish.result.package_id], ["field.status", publish.result.status]]} />}
      </Card>

      <Card title="ad.passkeysTitle">
        <ActionStatus action={passkeys} />
        {passkeys.result && <p>{t("ad.passkeyCount", { count: passkeys.result.passkeys.length })}</p>}
      </Card>

      <Card title="ad.erasureTitle">
        <form
          className="stack"
          onSubmit={(e: FormEvent) => {
            e.preventDefault();
            void erase.run(() => api.requestErasure(Number(erasureUserId)), STEP_UP.erasureRequest);
          }}
        >
          <p className="muted">{t("ad.erasureHelp")}</p>
          <Field label="field.userId">
            <input inputMode="numeric" value={erasureUserId} onChange={(e) => setErasureUserId(e.target.value)} required />
          </Field>
          <ActionStatus action={erase} />
          {erase.result && (
            <Facts
              rows={[
                ["field.userId", erase.result.user_id],
                ["field.status", erase.result.status],
              ]}
            />
          )}
          <button type="submit" className="btn" disabled={erase.busy}>
            {t("ad.erasureSubmit")}
          </button>
        </form>
      </Card>

      <Card title="ad.incidentsTitle">
        <IncidentList />
        <form
          className="stack"
          onSubmit={(e: FormEvent) => {
            e.preventDefault();
            void close.run(() => api.closeIncident(Number(closeId), closeText.trim()), STEP_UP.incidentClose);
          }}
        >
          <h3>{t("ad.closeTitle")}</h3>
          <p className="muted">{t("ad.closeHelp")}</p>
          <Field label="field.incidentId">
            <input inputMode="numeric" value={closeId} onChange={(e) => setCloseId(e.target.value)} required />
          </Field>
          <Field label="field.closureNote">
            <textarea value={closeText} onChange={(e) => setCloseText(e.target.value)} maxLength={2000} required />
          </Field>
          <ActionStatus action={close} />
          {close.result && (
            <Facts
              rows={[
                ["field.incidentId", close.result.incident.id],
                ["field.status", close.result.incident.status],
              ]}
            />
          )}
          <button type="submit" className="btn" disabled={close.busy}>
            {t("ad.closeSubmit")}
          </button>
        </form>
      </Card>

      <Card title="ad.breakGlassTitle">
        <form
          className="stack"
          onSubmit={(e: FormEvent) => {
            e.preventDefault();
            void breakGlass.run(() => api.approveBreakGlass(Number(breakGlassId)), STEP_UP.breakGlassApprove);
          }}
        >
          <p className="muted">{t("ad.breakGlassHelp")}</p>
          <Field label="field.requestId">
            <input inputMode="numeric" value={breakGlassId} onChange={(e) => setBreakGlassId(e.target.value)} required />
          </Field>
          <ActionStatus action={breakGlass} />
          {breakGlass.result && (
            <Facts
              rows={[
                ["field.requestId", breakGlass.result.request_id],
                ["field.status", breakGlass.result.status],
                ["field.activeUntil", breakGlass.result.active_until],
              ]}
            />
          )}
          <button type="submit" className="btn" disabled={breakGlass.busy}>
            {t("ad.breakGlassSubmit")}
          </button>
        </form>
      </Card>

      <Card title="ad.driftTitle">
        <DriftChecks />
      </Card>

      <Card title="ad.changeTitle">
        <ChangeRequests />
      </Card>

      <Card title="ad.killTitle">
        <KillSwitch />
      </Card>

      <Card title="ad.sourcesTitle">
        <SourcesPanel />
      </Card>

      <Card title="ad.metadataTitle">
        <MetadataPanel />
      </Card>
    </div>
  );
}
