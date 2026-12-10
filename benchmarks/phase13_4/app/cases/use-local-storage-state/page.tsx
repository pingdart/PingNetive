import useLocalStorageState from "use-local-storage-state";
export default function P() { const [v] = useLocalStorageState("k", { defaultValue: 4 }); return <p>{v}</p>; }
