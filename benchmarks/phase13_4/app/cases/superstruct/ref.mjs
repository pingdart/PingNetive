import { object, string, is } from "superstruct"; const S = object({ a: string() }); console.log(String(is({ a: "ok" }, S)));
