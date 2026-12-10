import { useDebounce } from "use-debounce";
export default function P() { const [val] = useDebounce("abc", 100); return <p>{val}</p>; }
