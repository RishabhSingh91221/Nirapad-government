import { useCallback, useState, type ReactNode } from "react";
import { ApiClientError } from "../api/client";
import { errorKey } from "../api/errors";
import { runStepUp } from "../api/stepUp";
import { useI18n, type MessageKey } from "../i18n";

export function Card({ title, children }: { title: MessageKey; children: ReactNode }) {
  const { t } = useI18n();
  return (
    <section className="card">
      <h2>{t(title)}</h2>
      {children}
    </section>
  );
}

export function Notice({ tone, children }: { tone: "error" | "ok" | "info"; children: ReactNode }) {
  return (
    <p className={`notice notice-${tone}`} role={tone === "error" ? "alert" : "status"}>
      {children}
    </p>
  );
}

/** Wraps a control and its visible label, so the label is announced with the control. */
export function Field({ label, children }: { label: MessageKey; children: ReactNode }) {
  const { t } = useI18n();
  return (
    <label className="field">
      <span className="field-label">{t(label)}</span>
      {children}
    </label>
  );
}

export function Facts({ rows }: { rows: [MessageKey, string | number | boolean | null][] }) {
  const { t } = useI18n();
  return (
    <dl className="facts">
      {rows.map(([key, value]) => (
        <div key={key}>
          <dt>{t(key)}</dt>
          <dd>{value === null ? "—" : typeof value === "boolean" ? t(value ? "common.yes" : "common.no") : String(value)}</dd>
        </div>
      ))}
    </dl>
  );
}

type ActionState<T> = {
  busy: boolean;
  error: MessageKey | null;
  result: T | null;
};

const IDLE = { busy: false, error: null, result: null };

/**
 * Runs one user action. When the server answers step_up_required and a policy action is
 * given, it performs the passkey step-up once and retries the call a single time.
 * `onError` receives the raw error after the state is set, for callers that must react
 * to a specific code (for example mfa_required).
 */
export function useAction<T>() {
  const [state, setState] = useState<ActionState<T>>(IDLE);

  const run = useCallback(
    async (
      call: () => Promise<T>,
      stepUpAction?: string,
      onError?: (err: unknown) => void
    ): Promise<T | undefined> => {
      setState({ busy: true, error: null, result: null });
      try {
        let value: T;
        try {
          value = await call();
        } catch (err) {
          if (stepUpAction && err instanceof ApiClientError && err.code === "step_up_required") {
            await runStepUp(stepUpAction);
            value = await call();
          } else {
            throw err;
          }
        }
        setState({ busy: false, error: null, result: value });
        return value;
      } catch (err) {
        setState({ busy: false, error: errorKey(err), result: null });
        onError?.(err);
        return undefined;
      }
    },
    []
  );

  const reset = useCallback(() => setState(IDLE), []);

  return { ...state, run, reset };
}

export function ActionStatus<T>({ action }: { action: ActionState<T> }) {
  const { t } = useI18n();
  if (action.busy) return <p className="muted">{t("common.busy")}</p>;
  if (action.error) return <Notice tone="error">{t(action.error)}</Notice>;
  return null;
}
