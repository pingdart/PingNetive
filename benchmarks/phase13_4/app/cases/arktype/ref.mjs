import { type } from "arktype"; const User = type({ name: "string" }); const out = User({ name: "Ada" }); console.log(String(!(out instanceof type.errors)));
