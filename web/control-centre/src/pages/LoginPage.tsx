import { useState, type FormEvent } from "react";
import { useSession } from "../auth/SessionContext";
import { useI18n } from "../i18n";
import { ActionStatus, Field, useAction } from "../components/ui";

export function LoginPage() {
  const { t } = useI18n();
  const { signIn } = useSession();
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const action = useAction<void>();

  function submit(e: FormEvent) {
    e.preventDefault();
    action.run(() => signIn(username, password));
  }

  return (
    <main className="narrow">
      <h1>{t("login.title")}</h1>
      <p className="muted">{t("login.help")}</p>
      <form onSubmit={submit} className="card stack">
        <Field label="login.username">
          <input
            autoComplete="username"
            value={username}
            onChange={(e) => setUsername(e.target.value)}
            required
          />
        </Field>
        <Field label="login.password">
          <input
            type="password"
            autoComplete="current-password"
            value={password}
            onChange={(e) => setPassword(e.target.value)}
            required
          />
        </Field>
        <ActionStatus action={action} />
        <button type="submit" className="btn btn-primary" disabled={action.busy}>
          {t("login.submit")}
        </button>
      </form>
    </main>
  );
}
