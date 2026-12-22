import { useI18n } from "../i18n";

/** Phase 0 indicator shown on every page. Mirrors the shadow block returned by the API. */
export function ShadowBanner() {
  const { t } = useI18n();
  return (
    <div className="shadow-banner" role="status" aria-live="polite">
      {t("shadow.banner")}
    </div>
  );
}
