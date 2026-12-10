import clsx from "clsx";
export default function P() { return <p>{clsx("a", false && "b", "c")}</p>; }
