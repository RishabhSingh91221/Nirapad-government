import { useState, type FormEvent } from "react";
import {
  api,
  type PublishResponse,
  type QualityExceptionResponse,
  type UploadResponse,
  type UnitResponse,
  type RecommendationResponse,
} from "../api/endpoints";
import { useAccountId } from "../auth/SessionContext";
import { bufferToBase64 } from "../api/base64url";
import { CLASS_KEY, GEO_LEVEL_KEY, GEO_LEVELS, UPLOAD_CLASSES } from "../domain";
import { STEP_UP } from "../roles";
import { useI18n } from "../i18n";
import { ActionStatus, Card, Facts, Field, useAction } from "../components/ui";
import { MetadataPanel, SourcesPanel } from "../components/Ingest";

const dayNumber = (date: string) => Math.floor(Date.parse(`${date}T00:00:00Z`) / 86_400_000);

export function DataStewardScreen() {
  const { t } = useI18n();
  const accountId = useAccountId();

  const [file, setFile] = useState<File | null>(null);
  const [classification, setClassification] = useState<(typeof UPLOAD_CLASSES)[number]>("internal");
  const stage = useAction<UploadResponse>();

  const [stagedId, setStagedId] = useState("");
  const publish = useAction<PublishResponse>();

  const [code, setCode] = useState("");
  const [nameEn, setNameEn] = useState("");
  const [nameHi, setNameHi] = useState("");
  const [level, setLevel] = useState<(typeof GEO_LEVELS)[number]>("district");
  const [parentId, setParentId] = useState("");
  const [validFrom, setValidFrom] = useState("1970-01-01");
  const [validTo, setValidTo] = useState("");
  const unit = useAction<UnitResponse>();

  const [recId, setRecId] = useState("");
  const decide = useAction<RecommendationResponse>();

  const [qualityUploadId, setQualityUploadId] = useState("");
  const [qualityReason, setQualityReason] = useState("");
  const quality = useAction<QualityExceptionResponse>();

  async function onQuality(e: FormEvent) {
    e.preventDefault();
    await quality.run(
      () => api.qualityException(Number(qualityUploadId), qualityReason.trim()),
      STEP_UP.qualityException
    );
  }

  async function onStage(e: FormEvent) {
    e.preventDefault();
    if (!file) return;
    const content = bufferToBase64(await file.arrayBuffer());
    await stage.run(() =>
      api.uploadStage({
        uploader_id: accountId,
        filename: file.name,
        content_base64: content,
        classification,
      })
    );
  }

  async function onPublish(e: FormEvent) {
    e.preventDefault();
    await publish.run(() => api.uploadPublish(Number(stagedId), accountId), STEP_UP.uploadPublish);
  }

  async function onUnit(e: FormEvent) {
    e.preventDefault();
    await unit.run(
      () =>
        api.createUnit({
          code: code.trim(),
          name_en: nameEn.trim(),
          name_hi: nameHi.trim(),
          level,
          parent_id: parentId.trim() === "" ? null : Number(parentId),
          valid_from_day: dayNumber(validFrom),
          valid_to_day: validTo === "" ? null : dayNumber(validTo),
        }),
      STEP_UP.geoCreate
    );
  }

  async function onDecide(decision: "accepted" | "rejected") {
    await decide.run(() => api.decideRecommendation(Number(recId), decision));
  }

  return (
    <div className="stack">
      <Card title="ds.uploadTitle">
        <form onSubmit={onStage} className="stack">
          <Field label="ds.file">
            <input type="file" onChange={(e) => setFile(e.target.files?.[0] ?? null)} required />
          </Field>
          <Field label="ds.classification">
            <select value={classification} onChange={(e) => setClassification(e.target.value as (typeof UPLOAD_CLASSES)[number])}>
              {UPLOAD_CLASSES.map((c) => (
                <option key={c} value={c}>
                  {t(CLASS_KEY[c])}
                </option>
              ))}
            </select>
          </Field>
          <ActionStatus action={stage} />
          {stage.result && (
            <Facts
              rows={[
                ["field.uploadId", stage.result.id],
                ["field.status", stage.result.status],
                ["field.rowCount", stage.result.row_count],
                ["field.sha256", stage.result.sha256],
              ]}
            />
          )}
          <button type="submit" className="btn btn-primary" disabled={!file || stage.busy}>
            {t("ds.stageSubmit")}
          </button>
        </form>
      </Card>

      <Card title="ds.publishTitle">
        <p className="muted">{t("ds.publishHelp")}</p>
        <form onSubmit={onPublish} className="form-row">
          <Field label="field.uploadId">
            <input inputMode="numeric" value={stagedId} onChange={(e) => setStagedId(e.target.value)} required />
          </Field>
          <button type="submit" className="btn" disabled={publish.busy}>
            {t("ds.publishSubmit")}
          </button>
        </form>
        <ActionStatus action={publish} />
        {publish.result && <Facts rows={[["field.status", publish.result.status]]} />}
      </Card>

      <Card title="ds.qualityTitle">
        <form onSubmit={onQuality} className="stack">
          <p className="muted">{t("ds.qualityHelp")}</p>
          <Field label="field.uploadId">
            <input
              inputMode="numeric"
              value={qualityUploadId}
              onChange={(e) => setQualityUploadId(e.target.value)}
              required
            />
          </Field>
          <Field label="field.exceptionReason">
            <textarea
              value={qualityReason}
              onChange={(e) => setQualityReason(e.target.value)}
              maxLength={1000}
              required
            />
          </Field>
          <ActionStatus action={quality} />
          {quality.result && (
            <Facts
              rows={[
                ["field.uploadId", quality.result.upload_id],
                ["field.status", quality.result.status],
              ]}
            />
          )}
          <button type="submit" className="btn" disabled={quality.busy}>
            {t("ds.qualitySubmit")}
          </button>
        </form>
      </Card>

      <Card title="ds.geoTitle">
        <form onSubmit={onUnit} className="stack">
          <Field label="field.code">
            <input value={code} onChange={(e) => setCode(e.target.value)} maxLength={32} required />
          </Field>
          <Field label="field.nameEn">
            <input value={nameEn} onChange={(e) => setNameEn(e.target.value)} required />
          </Field>
          <Field label="field.nameHi">
            <input value={nameHi} onChange={(e) => setNameHi(e.target.value)} required />
          </Field>
          <Field label="field.level">
            <select value={level} onChange={(e) => setLevel(e.target.value as (typeof GEO_LEVELS)[number])}>
              {GEO_LEVELS.map((l) => (
                <option key={l} value={l}>
                  {t(GEO_LEVEL_KEY[l])}
                </option>
              ))}
            </select>
          </Field>
          <Field label="field.parentId">
            <input inputMode="numeric" value={parentId} onChange={(e) => setParentId(e.target.value)} />
          </Field>
          <Field label="field.validFrom">
            <input type="date" value={validFrom} onChange={(e) => setValidFrom(e.target.value)} required />
          </Field>
          <Field label="field.validTo">
            <input type="date" value={validTo} onChange={(e) => setValidTo(e.target.value)} />
          </Field>
          <ActionStatus action={unit} />
          {unit.result && (
            <Facts
              rows={[
                ["field.id", unit.result.id],
                ["field.code", unit.result.code],
                ["field.validFrom", unit.result.valid_from_day],
                ["field.validTo", unit.result.valid_to_day ?? "—"],
              ]}
            />
          )}
          <button type="submit" className="btn" disabled={unit.busy}>
            {t("ds.geoSubmit")}
          </button>
        </form>
      </Card>

      <Card title="ds.decisionTitle">
        <div className="form-row">
          <Field label="field.recommendationId">
            <input inputMode="numeric" value={recId} onChange={(e) => setRecId(e.target.value)} />
          </Field>
          <button type="button" className="btn" disabled={!recId || decide.busy} onClick={() => void onDecide("accepted")}>
            {t("ds.accept")}
          </button>
          <button type="button" className="btn" disabled={!recId || decide.busy} onClick={() => void onDecide("rejected")}>
            {t("ds.reject")}
          </button>
        </div>
        <ActionStatus action={decide} />
        {decide.result && (
          <Facts
            rows={[
              ["field.id", decide.result.id],
              ["field.decision", decide.result.decision === "accepted" ? t("value.decision.accepted") : t("value.decision.rejected")],
            ]}
          />
        )}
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
