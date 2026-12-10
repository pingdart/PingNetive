import { useImmer } from "use-immer";
export default function P() { const [st] = useImmer({ v: 1 }); return <p>{st.v}</p>; }
