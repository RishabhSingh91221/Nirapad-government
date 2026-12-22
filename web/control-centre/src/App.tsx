import { useState, type JSX, type ReactNode } from "react";
import { ShadowBanner } from "./components/ShadowBanner";
import { I18nProvider, useI18n, type Locale } from "./i18n";
import { SessionProvider, useSession } from "./auth/SessionContext";
import { LoginPage } from "./pages/LoginPage";
import { MfaPage } from "./pages/MfaPage";
import { ViewerScreen } from "./pages/ViewerScreen";
import { BreakGlassScreen } from "./pages/BreakGlassScreen";
import { CitizenScreen } from "./pages/CitizenScreen";
import { FieldOfficerScreen } from "./pages/FieldOfficerScreen";
import { DataStewardScreen } from "./pages/DataStewardScreen";
import { ModelStewardScreen } from "./pages/ModelStewardScreen";
import { AlertApproverScreen } from "./pages/AlertApproverScreen";
import { AdminScreen } from "./pages/AdminScreen";
import { AuditorScreen } from "./pages/AuditorScreen";
import { ROLE_LABEL, orderedRoles } from "./roles";
import type { Role } from "./api/endpoints";
import { CommandPalette, UniversalFilters } from "./components/Shell";

const SCREENS: Record<Role, () => JSX.Element> = {
  viewer: ViewerScreen,
  citizen: CitizenScreen,
  field_officer: FieldOfficerScreen,
  data_steward: DataStewardScreen,
  model_steward: ModelStewardScreen,
  alert_approver: AlertApproverScreen,
  admin: AdminScreen,
  auditor: AuditorScreen,
  // Each role uses the screen whose routes it holds. The server refuses anything outside the
  // role's policy, so a screen cannot grant access.
  geography_admin: DataStewardScreen,
  domain_admin: AdminScreen,
  district_admin: ViewerScreen,
  super_admin: BreakGlassScreen,
};

export function App() {
  return (
    <I18nProvider>
      <SessionProvider>
        <Gate />
      </SessionProvider>
    </I18nProvider>
  );
}

function Gate() {
  const { t } = useI18n();
  const { session } = useSession();

  if (session.phase === "loading") {
    return (
      <Frame>
        <p className="muted">{t("common.loading")}</p>
      </Frame>
    );
  }
  if (session.phase === "anonymous") {
    return (
      <Frame>
        <LoginPage />
      </Frame>
    );
  }
  if (session.phase === "mfa") {
    return (
      <Frame>
        <MfaPage />
      </Frame>
    );
  }
  return <Console roles={session.roles} />;
}

function Frame({ children }: { children: ReactNode }) {
  return (
    <div className="app">
      <ShadowBanner />
      <Header />
      <div className="workspace">
        <aside className="workspace-nav" aria-label="Control Centre navigation">
          <strong>Control Centre</strong>
          <a href="#overview">Overview</a>
          <a href="#operations">Operations</a>
          <a href="#governance">Governance</a>
          <a href="#audit">Audit</a>
        </aside>
        <main className="content">
          <UniversalFilters />
          {children}
        </main>
      </div>
    </div>
  );
}

function Header() {
  const { t, locale, setLocale } = useI18n();
  const { session, signOut } = useSession();
  return (
    <header className="topbar">
      <strong className="brand">{t("app.title")}</strong>
      <div className="topbar-actions">
        <CommandPalette />
        <label className="locale">
          <span className="sr-only">{t("locale.label")}</span>
          <select value={locale} onChange={(e) => setLocale(e.target.value as Locale)}>
            <option value="en">{t("locale.en")}</option>
            <option value="hi">{t("locale.hi")}</option>
          </select>
        </label>
        {session.phase !== "loading" && session.phase !== "anonymous" && (
          <button type="button" className="btn link" onClick={() => void signOut()}>
            {t("common.signOut")}
          </button>
        )}
      </div>
    </header>
  );
}

function Console({ roles }: { roles: Role[] }) {
  const { t } = useI18n();
  const assigned = orderedRoles(roles);
  const [selected, setSelected] = useState<Role | null>(assigned[0] ?? null);

  if (selected === null) {
    return (
      <Frame>
        <p className="notice notice-error" role="alert">
          {t("console.noRole")}
        </p>
      </Frame>
    );
  }

  const Screen = SCREENS[selected];
  return (
    <Frame>
      {assigned.length > 1 && (
        <nav className="tabs" aria-label={t("console.roles")}>
          {assigned.map((r) => (
            <button
              key={r}
              type="button"
              className="tab"
              aria-pressed={r === selected}
              onClick={() => setSelected(r)}
            >
              {t(ROLE_LABEL[r])}
            </button>
          ))}
        </nav>
      )}
      <h1>{t(ROLE_LABEL[selected])}</h1>
      <Screen />
    </Frame>
  );
}
