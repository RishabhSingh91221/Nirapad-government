import { describe, expect, it } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { App } from "../src/App";
import { ShadowBanner } from "../src/components/ShadowBanner";
import { I18nProvider } from "../src/i18n";

describe("render smoke", () => {
  it("shows the Phase 0 shadow banner from the catalogue", () => {
    const html = renderToStaticMarkup(
      <I18nProvider>
        <ShadowBanner />
      </I18nProvider>
    );
    expect(html).toContain("PHASE 0 SHADOW");
    expect(html).toContain('role="status"');
  });

  it("renders the app shell in its initial loading state", () => {
    // Session restore runs in an effect, which does not run during server rendering.
    const html = renderToStaticMarkup(<App />);
    expect(html).toContain("NIRAPAD Control Centre");
    expect(html).toContain("Loading…");
    expect(html).toContain("PHASE 0 SHADOW");
  });
});
