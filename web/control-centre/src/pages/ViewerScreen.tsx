import { useEffect } from "react";
import { api, type CatalogueResponse, type CurrentIndexResponse } from "../api/endpoints";
import { useI18n } from "../i18n";
import { ActionStatus, Card, Facts, useAction } from "../components/ui";
import { PackageLookup, UnitLookup } from "../components/Lookups";

export function ViewerScreen() {
  const { t } = useI18n();
  const index = useAction<CurrentIndexResponse>();
  const catalogue = useAction<CatalogueResponse>();

  useEffect(() => {
    void index.run(() => api.currentIndex());
    void catalogue.run(() => api.catalogue());
    // Load once when the screen opens.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const groups = catalogue.result?.subsystems ?? [];
  const count = (g: string) => groups.filter((s) => s.group === g).length;

  return (
    <div className="stack">
      <Card title="viewer.indexTitle">
        <ActionStatus action={index} />
        {index.result && (
          <Facts
            rows={[
              ["field.version", index.result.version],
              ["field.status", index.result.status === "approved" ? t("value.index_status.approved") : null],
            ]}
          />
        )}
        {index.result && index.result.version === null && <p className="muted">{t("viewer.noIndex")}</p>}
      </Card>

      <Card title="viewer.catalogueTitle">
        <ActionStatus action={catalogue} />
        {catalogue.result && (
          <Facts
            rows={[
              ["viewer.subsystemCount", catalogue.result.count],
              ["group.analytical", count("analytical")],
              ["group.control", count("control")],
              ["group.field", count("field")],
              ["group.platform", count("platform")],
            ]}
          />
        )}
      </Card>

      <Card title="viewer.unitTitle">
        <UnitLookup />
      </Card>

      <Card title="viewer.packageTitle">
        <PackageLookup />
      </Card>
    </div>
  );
}
