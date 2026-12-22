import React from "react";
import ReactDOM from "react-dom/client";
import "./styles.css";

type Locale = "en" | "hi";

type PublicAdvisory = {
  id: number;
  level: string;
  title_en: string;
  title_hi: string;
  body_en: string;
  body_hi: string;
  issuing_authority: string;
  issued_at: number;
  valid_from: number;
  valid_until: number;
};

type PublicService = {
  id: number;
  name_en: string;
  name_hi: string;
  category: string;
  status: string;
  hours: string;
  caveat: string;
  source_version: string;
  updated_at: number;
};

const copy = {
  en: {
    title: "NIRAPAD Citizen",
    subtitle: "Approved public information",
    shadow: "Phase 0: information only. No public warning is issued by this app.",
    advisories: "Public advisories",
    report: "Community report",
    reportHelp: "Reports are unverified until reviewed. Do not include exact addresses or personal identifiers.",
    category: "Category",
    description: "Description",
    precision: "Location precision",
    submit: "Submit report",
    services: "Public services",
    privacy: "Privacy and data rights",
    feedback: "Feedback",
    reportingOnline: "Reporting is available to signed-in users. Do not send sensitive personal data.",
    stale: "The public data could not be refreshed. It may be stale.",
  },
  hi: {
    title: "निरापद नागरिक",
    subtitle: "स्वीकृत सार्वजनिक जानकारी",
    shadow: "चरण 0: केवल जानकारी। यह ऐप सार्वजनिक चेतावनी जारी नहीं करता।",
    advisories: "सार्वजनिक सलाह",
    report: "सामुदायिक रिपोर्ट",
    reportHelp: "रिपोर्ट समीक्षा से पहले असत्यापित रहती है। सटीक पता या व्यक्तिगत पहचान न दें।",
    category: "श्रेणी",
    description: "विवरण",
    precision: "स्थान की सटीकता",
    submit: "रिपोर्ट भेजें",
    services: "सार्वजनिक सेवाएँ",
    privacy: "गोपनीयता और डेटा अधिकार",
    feedback: "प्रतिक्रिया",
    reportingOnline: "रिपोर्ट केवल साइन-इन उपयोगकर्ताओं के लिए उपलब्ध है। संवेदनशील व्यक्तिगत डेटा न भेजें।",
    stale: "सार्वजनिक डेटा रीफ्रेश नहीं हुआ। यह पुराना हो सकता है।",
  },
} as const;

function App() {
  const [locale, setLocale] = React.useState<Locale>("en");
  const [receipt, setReceipt] = React.useState("");
  const [advisories, setAdvisories] = React.useState<PublicAdvisory[]>([]);
  const [services, setServices] = React.useState<PublicService[]>([]);
  const [publicStatus, setPublicStatus] = React.useState("");
  const t = copy[locale];

  React.useEffect(() => {
    Promise.all([
      fetch("/v1/public/advisories").then((r) => r.ok ? r.json() : Promise.reject()),
      fetch("/v1/public/services").then((r) => r.ok ? r.json() : Promise.reject()),
    ]).then(([a, s]) => {
      setAdvisories(a.items ?? []);
      setServices(s.items ?? []);
      setPublicStatus("");
    }).catch(() => setPublicStatus(t.stale));
  }, [t.stale]);

  async function submitReport(event: React.FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    const response = await fetch("/v1/recommendations", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        category: form.get("category"),
        body: form.get("description"),
        unit_id: Number(form.get("unit_id")),
        day: Math.floor(Date.now() / 86_400_000),
      }),
    });
    if (response.ok) {
      setReceipt(locale === "en"
        ? "Report received. It remains unverified until review."
        : "रिपोर्ट प्राप्त हुई। समीक्षा से पहले यह असत्यापित रहेगी।");
      event.currentTarget.reset();
    } else {
      setReceipt(locale === "en" ? "Submission was not accepted." : "रिपोर्ट स्वीकार नहीं हुई।");
    }
  }

  return (
    <main>
      <header>
        <div>
          <strong>{t.title}</strong>
          <span>{t.subtitle}</span>
        </div>
        <label>
          <span className="sr-only">Language</span>
          <select value={locale} onChange={(event) => setLocale(event.target.value as Locale)}>
            <option value="en">English</option>
            <option value="hi">हिन्दी</option>
          </select>
        </label>
      </header>
      <div className="shadow" role="status">{t.shadow}</div>
      <section aria-labelledby="advisories">
        <h1 id="advisories">{t.advisories}</h1>
        {publicStatus && <p className="stale" role="status">{publicStatus}</p>}
        {advisories.length === 0
          ? <p className="empty">No approved public advisory is currently available.</p>
          : advisories.map((item) => (
              <article className="advisory" key={item.id}>
                <h2>{locale === "hi" ? item.title_hi : item.title_en}</h2>
                <p>{locale === "hi" ? item.body_hi : item.body_en}</p>
                <dl>
                  <dt>Authority</dt><dd>{item.issuing_authority}</dd>
                  <dt>Valid until</dt><dd>{new Date(item.valid_until * 1000).toLocaleString()}</dd>
                  <dt>Level</dt><dd>{item.level}</dd>
                </dl>
              </article>
            ))}
      </section>
      <section aria-labelledby="services">
        <h2 id="services">{t.services}</h2>
        {services.length === 0
          ? <p className="empty">No approved public service directory entries are available.</p>
          : <div className="service-list">{services.map((item) => (
              <article key={item.id}>
                <strong>{locale === "hi" ? item.name_hi : item.name_en}</strong>
                <span>{item.category} • {item.status}</span>
                {item.hours && <span>{item.hours}</span>}
                {item.caveat && <span>{item.caveat}</span>}
              </article>
            ))}</div>}
      </section>
      <section aria-labelledby="report">
        <h2 id="report">{t.report}</h2>
        <p className="help">{t.reportHelp}</p>
        <p className="help">{t.reportingOnline}</p>
        <form onSubmit={submitReport}>
          <label>{t.category}
            <select name="category" required>
              <option value="waterlogging">Waterlogging</option>
              <option value="road_damage">Road damage</option>
              <option value="rainfall">Rainfall</option>
              <option value="landslide">Landslide</option>
            </select>
          </label>
          <label>{t.description}
            <textarea name="description" minLength={10} maxLength={2000} required />
          </label>
          <label>Geographic unit ID
            <input name="unit_id" type="number" min="1" required />
          </label>
          <label>{t.precision}
            <select name="precision">
              <option value="approximate">Approximate</option>
              <option value="precise">Precise</option>
              <option value="none">No location</option>
            </select>
          </label>
          <button type="submit">{t.submit}</button>
        </form>
        {receipt && <p role="status">{receipt}</p>}
      </section>
      <section aria-labelledby="privacy">
        <h2 id="privacy">{t.privacy}</h2>
        <p>The app does not track continuous location or use advertising. Reports and account data are retained only for the stated purpose and review period.</p>
        <a href="mailto:privacy@nirapad.invalid">Privacy contact</a>
      </section>
    </main>
  );
}

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode><App /></React.StrictMode>,
);

if ("serviceWorker" in navigator) {
  window.addEventListener("load", () => void navigator.serviceWorker.register("/sw.js"));
}
