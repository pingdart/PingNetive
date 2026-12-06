export type CustomerTier = "Enterprise" | "Growth" | "Starter";

export interface Customer {
  id: string;
  name: string;
  company: string;
  email: string;
  city: string;
  tier: CustomerTier;
  status: "Active" | "Trial" | "Paused";
  mrr: number;
  notes: string;
}

export const DEMO_CUSTOMERS: Customer[] = [
  {
    id: "cust_01",
    name: "Ananya Rao",
    company: "Deccan Cloud Systems",
    email: "ananya@deccancloud.in",
    city: "Hyderabad (హైదరాబాద్)",
    tier: "Enterprise",
    status: "Active",
    mrr: 4200,
    notes: "Runs multi-region Android + Desktop fleet dashboards on PingNative.",
  },
  {
    id: "cust_02",
    name: "Marcus Chen",
    company: "Northstar Logistics",
    email: "m.chen@northstar.io",
    city: "Seattle",
    tier: "Growth",
    status: "Active",
    mrr: 1850,
    notes: "Uses offline storage and barcode warehouse workflows.",
  },
  {
    id: "cust_03",
    name: "Elena Rostova",
    company: "Baltic FinTech Labs",
    email: "elena@balticfintech.eu",
    city: "Tallinn",
    tier: "Enterprise",
    status: "Trial",
    mrr: 3100,
    notes: "Evaluating hardware keystore token persistence across mobile & Win32.",
  },
  {
    id: "cust_04",
    name: "Kiran Varma",
    company: "Krishna AgriTech",
    email: "kiran@krishnaagri.in",
    city: "Vijayawada (విజయవాడ)",
    tier: "Starter",
    status: "Active",
    mrr: 650,
    notes: "Telugu field-agent app with offline customer lookup.",
  },
];
