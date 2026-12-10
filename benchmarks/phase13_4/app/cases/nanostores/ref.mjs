import { atom } from "nanostores"; const a = atom(7); a.set(9); console.log(String(a.get()));
