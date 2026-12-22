import { useState, type FormEvent } from "react";
import {
  api,
  type ComputeResponse,
  type EvaluateResponse,
  type IndexComponent,
  type ThresholdResponse,
  type VersionResponse,
} from "../api/endpoints";
import { COMPONENT_KEY, INDEX_COMPONENTS } from "../domain";
import { useI18n } from "../i18n";
import { ActionStatus, Card, Facts, Field, useAction } from "../components/ui";

type Blank = Record<IndexComponent, string>;
const blank = (): Blank => Object.fromEntries(INDEX_COMPONENTS.map((c) => [c, ""])) as Blank;

export function ModelStewardScreen() {
  const { t } = useI18n();

  const [watch, setWatch] = useState("");
  const [warning, setWarning] = useState("");
  const [emergency, setEmergency] = useState("");
  const [hysteresis, setHysteresis] = useState("0");
  const thresholds = useAction<ThresholdResponse>();

  const [weights, setWeights] = useState<Blank>(blank);
  const weightsAction = useAction<VersionResponse>();

  const [scores, setScores] = useState<Blank>(blank);
  const compute = useAction<ComputeResponse>();

  const [unitId, setUnitId] = useState("");
  const [levelM, setLevelM] = useState("");
  const [evaluatedAt, setEvaluatedAt] = useState(() => String(Math.floor(Date.now() / 1000)));
  const evaluate = useAction<EvaluateResponse>();

  function onThresholds(e: FormEvent) {
    e.preventDefault();
    void thresholds.run(() =>
      api.proposeThresholds({
        watch: Number(watch),
        warning: Number(warning),
        emergency: Number(emergency),
        hysteresis: Number(hysteresis),
      })
    );
  }

  function onWeights(e: FormEvent) {
    e.preventDefault();
    void weightsAction.run(() =>
      api.proposeWeights(INDEX_COMPONENTS.map((c) => ({ component: c, weight: Number(weights[c]) })))
    );
  }

  function onCompute(e: FormEvent) {
    e.preventDefault();
    void compute.run(() =>
      api.computeIndex(
        INDEX_COMPONENTS.map((c) => ({ component: c, score: scores[c].trim() === "" ? null : Number(scores[c]) }))
      )
    );
  }

  function onEvaluate(e: FormEvent) {
    e.preventDefault();
    void evaluate.run(() =>
      api.evaluateUnit(Number(unitId), { level_m: Number(levelM), evaluated_at: Number(evaluatedAt) })
    );
  }

  const numberField = (label: Parameters<typeof Field>[0]["label"], value: string, set: (v: string) => void, required = true) => (
    <Field label={label}>
      <input type="number" step="any" value={value} onChange={(e) => set(e.target.value)} required={required} />
    </Field>
  );

  return (
    <div className="stack">
      <Card title="ms.thresholdsTitle">
        <form onSubmit={onThresholds} className="stack">
          {numberField("field.watch", watch, setWatch)}
          {numberField("field.warning", warning, setWarning)}
          {numberField("field.emergency", emergency, setEmergency)}
          {numberField("field.hysteresis", hysteresis, setHysteresis)}
          <ActionStatus action={thresholds} />
          {thresholds.result && <Facts rows={[["field.id", thresholds.result.id], ["field.status", thresholds.result.status]]} />}
          <button type="submit" className="btn" disabled={thresholds.busy}>{t("ms.thresholdsSubmit")}</button>
        </form>
      </Card>

      <Card title="ms.weightsTitle">
        <form onSubmit={onWeights} className="stack">
          {INDEX_COMPONENTS.map((c) => (
            <Field key={c} label={COMPONENT_KEY[c]}>
              <input type="number" step="any" value={weights[c]} onChange={(e) => setWeights({ ...weights, [c]: e.target.value })} required />
            </Field>
          ))}
          <ActionStatus action={weightsAction} />
          {weightsAction.result && <Facts rows={[["field.version", weightsAction.result.version], ["field.status", weightsAction.result.status]]} />}
          <button type="submit" className="btn" disabled={weightsAction.busy}>{t("ms.weightsSubmit")}</button>
        </form>
      </Card>

      <Card title="ms.computeTitle">
        <form onSubmit={onCompute} className="stack">
          <p className="muted">{t("ms.computeHelp")}</p>
          {INDEX_COMPONENTS.map((c) => (
            <Field key={c} label={COMPONENT_KEY[c]}>
              <input type="number" step="any" value={scores[c]} onChange={(e) => setScores({ ...scores, [c]: e.target.value })} />
            </Field>
          ))}
          <ActionStatus action={compute} />
          {compute.result && <Facts rows={[["field.score", compute.result.score], ["field.coverage", compute.result.coverage]]} />}
          <button type="submit" className="btn" disabled={compute.busy}>{t("ms.computeSubmit")}</button>
        </form>
      </Card>

      <Card title="ms.evaluateTitle">
        <form onSubmit={onEvaluate} className="stack">
          <Field label="field.unitId">
            <input inputMode="numeric" value={unitId} onChange={(e) => setUnitId(e.target.value)} required />
          </Field>
          {numberField("field.levelM", levelM, setLevelM)}
          <Field label="field.evaluatedAt">
            <input inputMode="numeric" value={evaluatedAt} onChange={(e) => setEvaluatedAt(e.target.value)} required />
          </Field>
          <ActionStatus action={evaluate} />
          {evaluate.result && (
            <Facts rows={[["field.fromState", evaluate.result.from_state], ["field.toState", evaluate.result.to_state]]} />
          )}
          <button type="submit" className="btn" disabled={evaluate.busy}>{t("ms.evaluateSubmit")}</button>
        </form>
      </Card>
    </div>
  );
}
