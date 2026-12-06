"use client";

import { useState } from "react";
import { DEFAULT_COUNTER_MODEL, type CounterModel } from "../models";

export function useCounter(initial: CounterModel = DEFAULT_COUNTER_MODEL) {
  const [count, setCount] = useState(initial.value);
  const [step, setStep] = useState(initial.step);

  const increment = () => setCount((c) => c + step);
  const decrement = () => setCount((c) => c - step);
  const reset = () => setCount(initial.value);

  return {
    count,
    step,
    setStep,
    increment,
    decrement,
    reset,
  };
}
