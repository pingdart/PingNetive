import { createStore } from "redux"; const s = createStore((st = { v: 1 }, a) => a.type === "INC" ? { v: st.v + 1 } : st); s.dispatch({ type: "INC" }); console.log(String(s.getState().v));
