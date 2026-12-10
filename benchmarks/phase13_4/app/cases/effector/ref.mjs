import { createStore, createEvent } from "effector"; const inc = createEvent(); const st = createStore(2).on(inc, (s, n) => s + n); inc(3); console.log(String(st.getState()));
