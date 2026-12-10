import { useForm } from "@conform-to/react";
export default function P() { const [form] = useForm({}); return <p>{typeof form}</p>; }
