import { useI18n } from "../i18n";
import { Card } from "../components/ui";
import { PackageLookup, UnitLookup } from "../components/Lookups";

export function FieldOfficerScreen() {
  const { t } = useI18n();
  return (
    <div className="stack">
      <Card title="field.noteTitle">
        <p>{t("field.note")}</p>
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
