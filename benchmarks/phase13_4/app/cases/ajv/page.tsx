import Ajv from "ajv";
function runAjv() { const ajv = new Ajv(); const validate = ajv.compile({ type: "object", properties: { a: { type: "number" } }, required: ["a"] }); return validate({ a: 1 }); }
export default function P() { return <p>{String(runAjv())}</p>; }
