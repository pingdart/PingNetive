import Joi from "joi";
export default function P() { const S = Joi.object({ a: Joi.string().min(2).required() }); return <p>{String(!S.validate({ a: "ok" }).error)}</p>; }
