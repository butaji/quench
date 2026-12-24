let calls = 0;
export const names: string[] = [];
export function seen(name: string): number {
  names.push(name);
  return ++calls;
}
seen("start");
