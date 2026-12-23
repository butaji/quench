export function readCart(text: string | undefined): readonly number[] {
  if (text === undefined || text === "") return [];
  return text.split(".").map(Number).filter((id) => Number.isInteger(id) && id > 0).slice(0, 50);
}

export function writeCart(ids: readonly number[]): string {
  return ids.join(".");
}
