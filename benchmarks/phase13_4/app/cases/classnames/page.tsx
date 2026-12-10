import classNames from "classnames";
export default function P() { return <p>{classNames("a", { b: true, c: false })}</p>; }
