import { describe, expect, it } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { ChangeRequests, KillSwitch } from "../src/components/Governance";
import { MetadataPanel, SourcesPanel } from "../src/components/Ingest";
import { I18nProvider } from "../src/i18n";

/** Server-rendered markup of the controls: the labels and the action buttons are present. */
function render(node: React.ReactElement): string {
  return renderToStaticMarkup(<I18nProvider>{node}</I18nProvider>);
}

describe("governance and ingest screens render their controls", () => {
  it("change requests show the load form and the propose form", () => {
    const html = render(<ChangeRequests />);
    expect(html).toContain("Change ID");
    expect(html).toContain("Propose change");
  });

  it("kill switch shows the scope selector and the engage control", () => {
    const html = render(<KillSwitch />);
    expect(html).toContain("Engage stop");
    expect(html).toContain("Global (whole system)");
  });

  it("sources and metadata render their registration controls", () => {
    expect(render(<SourcesPanel />)).toContain("Register source");
    expect(render(<MetadataPanel />)).toContain("Add dependency");
  });
});
