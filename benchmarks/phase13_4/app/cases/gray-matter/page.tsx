import matter from "gray-matter";
export default function P() { return <p>{matter("---\ntitle: hi\n---\nbody").data.title}</p>; }
