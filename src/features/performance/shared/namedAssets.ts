/** The names as a sentence says them, and how many they are: what the words of a cost take. */
export function namedAssets(names: string[], language: string) {
  return { assets: new Intl.ListFormat(language).format(names), count: names.length };
}
