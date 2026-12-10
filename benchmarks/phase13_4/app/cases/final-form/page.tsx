import { createForm } from "final-form";
function runFf() { const f = createForm({ initialValues: { a: 3 }, onSubmit: () => {} }); return f.getState().values.a; }
export default function P() { return <p>{runFf()}</p>; }
