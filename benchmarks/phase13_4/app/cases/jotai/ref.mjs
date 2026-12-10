import { atom, createStore } from "jotai"; const a = atom(5); const s = createStore(); console.log(String(s.get(a)));
