export type UserRole = "admin" | "developer" | "viewer";

export interface UserModel {
  id: string;
  name: string;
  email: string;
  role: UserRole;
}

export interface LoginCredentials {
  email: string;
  password: string;
}

export const DEMO_USERS: UserModel[] = [
  {
    id: "usr_01",
    name: "Ravindra",
    email: "dev@pingnative.dev",
    role: "admin",
  },
  {
    id: "usr_02",
    name: "Alex Rivera",
    email: "alex@pingnative.dev",
    role: "developer",
  },
];
