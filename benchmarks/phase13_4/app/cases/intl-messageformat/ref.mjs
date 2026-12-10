import { IntlMessageFormat } from "intl-messageformat"; const m = new IntlMessageFormat("Hi {n}", "en-US"); console.log(String(m.format({ n: "Ada" })));
