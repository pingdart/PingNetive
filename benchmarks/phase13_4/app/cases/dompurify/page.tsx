import DOMPurify from "dompurify";
export default function P() { return <p>{typeof DOMPurify.sanitize}</p>; }
