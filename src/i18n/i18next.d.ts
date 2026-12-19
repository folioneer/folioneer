import type { DefaultNamespace, Namespace } from "i18next";

// A message carries its variables only when it has some (`I18nMessage`): `t(key, vars)` takes
// `undefined` at run time, and i18next 27 types it out. The type parameters are i18next's.
declare module "i18next" {
  interface TFunction<Ns extends Namespace = DefaultNamespace, KPrefix = undefined> {
    // biome-ignore lint/style/useShorthandFunctionType: an interface merges with i18next's own, a type does not.
    (key: string, vars?: Record<string, string | number>): string;
  }
}
