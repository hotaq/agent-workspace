// What a bot really gets of a category, as Rust rules it (vault/access.rs `rule_level` and `in_folder`): a rule on a
// category reaches its subcategories too, and the larger level wins.
export type Level = "always" | "relevant" | "never";
export const RANK: Record<Level, number> = { never: 0, relevant: 1, always: 2 };
export const inside = (folder: string, of: string) => folder === of || folder.startsWith(`${of}/`);

/** `rules`: one bot's category rules, by category. `floor` is what the categories above already give, `from` the one that
 *  gives it (undefined: none); no rule of the category itself can go under it */
export function effectiveLevel(rules: Record<string, Level>, folder: string) {
  let floor: Level = "never";
  let from: string | undefined;
  for (const [target, level] of Object.entries(rules)) {
    if (target !== folder && inside(folder, target) && RANK[level] > RANK[floor]) [floor, from] = [level, target];
  }
  const own = rules[folder] ?? "never";
  return { level: RANK[own] > RANK[floor] ? own : floor, floor, from };
}
