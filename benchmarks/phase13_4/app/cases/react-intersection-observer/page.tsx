import { useInView } from "react-intersection-observer";
export default function P() { const { inView } = useInView(); return <p>{String(inView)}</p>; }
