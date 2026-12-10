import * as v from "valibot"; const S = v.object({ a: v.pipe(v.string(), v.minLength(2)) }); console.log(String(v.safeParse(S, { a: "ok" }).success));
