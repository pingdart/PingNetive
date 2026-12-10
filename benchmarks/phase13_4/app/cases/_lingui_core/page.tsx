import { setupI18n } from "@lingui/core";
function runLingui() { const i18n = setupI18n(); i18n.load("en", { hi: "Hello" }); i18n.activate("en"); return i18n._("hi"); }
export default function P() { return <p>{runLingui()}</p>; }
