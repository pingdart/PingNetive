import IntlMessageFormat from "intl-messageformat";
function runImf() { const m = new IntlMessageFormat("Hi {n}", "en-US"); return m.format({ n: "Ada" } as any); }
export default function P() { return <p>{String(runImf())}</p>; }
