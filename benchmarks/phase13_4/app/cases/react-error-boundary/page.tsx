import { ErrorBoundary } from "react-error-boundary";
export default function P() { return <ErrorBoundary fallback={<p>err</p>}><p>ok</p></ErrorBoundary>; }
