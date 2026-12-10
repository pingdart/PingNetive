import { createForm } from "final-form"; const f = createForm({ initialValues: { a: 3 }, onSubmit: () => {} }); console.log(String(f.getState().values.a));
