export class GardenPainter {
  constructor(canvas: HTMLCanvasElement, index: number, dark: boolean, thumbnail: boolean);
  resize(width: number, height: number, ratio: number): void;
  advance(percent: number, seconds: number, quiet: boolean): "idle" | "grow" | "back";
  touch(x: number, y: number, timestamp: number): void;
  release(): void;
  readonly stirring: boolean;
}
