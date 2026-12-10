import { createMachine, createActor } from "xstate";
function runXs() { const m = createMachine({ initial: "idle", states: { idle: { on: { GO: "done" } }, done: {} } }); const a = createActor(m).start(); a.send({ type: "GO" }); return a.getSnapshot().value; }
export default function P() { return <p>{String(runXs())}</p>; }
