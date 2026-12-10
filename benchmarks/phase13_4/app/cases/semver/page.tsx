import semver from "semver";
export default function P() { return <p>{String(semver.gt("2.0.0", "1.5.0"))}</p>; }
