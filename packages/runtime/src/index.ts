export type PrimitiveState = number | string | boolean;

export interface StateSlot<T extends PrimitiveState = PrimitiveState> {
  slot: number;
  value: T;
}

export class PingStateStore {
  private readonly slots: PrimitiveState[] = [];

  init<T extends PrimitiveState>(slot: number, initial: T): void {
    this.slots[slot] = initial;
  }

  get<T extends PrimitiveState>(slot: number): T {
    return this.slots[slot] as T;
  }

  set<T extends PrimitiveState>(slot: number, next: T): void {
    this.slots[slot] = next;
  }
}
