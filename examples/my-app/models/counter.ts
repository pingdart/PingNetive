export interface CounterModel {
  value: number;
  step: number;
  updatedAt: string;
}

export const DEFAULT_COUNTER_MODEL: CounterModel = {
  value: 0,
  step: 1,
  updatedAt: "Initial",
};
