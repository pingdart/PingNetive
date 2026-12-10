import yaml from "js-yaml";
export default function P() { const doc = yaml.load("a: 42") as any; return <p>{doc.a}</p>; }
