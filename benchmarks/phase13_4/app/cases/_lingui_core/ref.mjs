import { setupI18n } from "@lingui/core"; const i18n = setupI18n(); i18n.load("en", { hi: "Hello" }); i18n.activate("en"); console.log(i18n._("hi"));
