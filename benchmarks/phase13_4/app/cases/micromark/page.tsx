import { micromark } from "micromark";
export default function P() { return <p>{micromark("# Hi")}</p>; }
