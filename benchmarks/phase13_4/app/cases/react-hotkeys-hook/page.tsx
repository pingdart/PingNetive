import { useHotkeys } from "react-hotkeys-hook";
export default function P() { useHotkeys("ctrl+k", () => {}); return <p>keys</p>; }
