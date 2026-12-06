export type DrawCommandKind = "FillRect" | "StrokeRect" | "DrawText";

export interface DisplayCommand {
  kind: DrawCommandKind;
  x: number;
  y: number;
  width: number;
  height: number;
  borderRadius?: number;
  color: string;
  text?: string;
  fontSize?: number;
}

export interface NativeSurface {
  resize(width: number, height: number): void;
  submit(commands: DisplayCommand[]): void;
}
