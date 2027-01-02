import type {
  AccountDeletionSummary,
  AccountError,
  FetchAccountAssetPricesError,
  FetchAllAssetPricesError,
  ImpliedCostBasis,
  Profile,
  ProfileMoveError,
  ProfileSummary,
  Wrapper,
  WrapperLists,
} from "@/bindings";
import { microToFormatted } from "@/lib/microUnits";
import { archivedAccountToI18n } from "@/ui/format/archivedAccount";
import { countriesInFormOrder } from "@/ui/format/choiceOptions";
import { formatIsoDateNumeric } from "@/ui/format/date";
import type { I18nMessage, SnackbarMessage } from "@/ui/format/i18n";

/**
 * ACC-023 — formats an account's account-wide unrealized P&L (account-currency
 * micros) to 2 decimals; "—" when the account has no computable holding (`null`).
 */
export function formatAccountRowTotalUnrealizedPnl(pnl: number | null): string {
  return pnl === null ? "—" : microToFormatted(pnl, 2);
}

/**
 * ACC-024 — formats an account's year-to-date performance (micro-percent) to a
 * signed percentage (e.g. "+8,00%" / "-3,70%"); "—" when `null` (no baseline /
 * zero Dietz denominator).
 */
export function formatAccountRowYtdPerformancePct(pct: number | null): string {
  if (pct === null) return "—";
  const sign = pct >= 0 ? "+" : "";
  return `${sign}${microToFormatted(pct, 2)}%`;
}

/**
 * F27 — Maps any asset-price fetch error (per-account or all-accounts) to a
 * snackbar message + severity. Pure function, no React, no useTranslation.
 *
 * Covers `FetchAccountAssetPricesError | FetchAllAssetPricesError` — both
 * compose AssetError + AccountError + FetchPriceTask on the wire.
 *
 * reviewer-arch FP: severity is intentionally narrower than SnackbarVariant
 * (no "success") because an error presenter never returns success — the narrow
 * union documents that constraint at the type level. See PR #NN.
 */
export function fetchPriceErrorToI18n(
  err: FetchAccountAssetPricesError | FetchAllAssetPricesError,
): SnackbarMessage {
  switch (err.code) {
    case "FetchAlreadyRunning":
      return { key: "mkt.fetch_already_running", severity: "info" };
    case "NoFetchableHoldings":
      return { key: "mkt.fetch_no_holdings", severity: "info" };
    case "NoExternalProvider":
      return { key: "error.NoExternalProvider", severity: "info" };
    case "AccountNotFound":
      return { key: "error.AccountNotFound", severity: "error" };
    case "NameAlreadyExists":
    case "DatabaseError":
      return { key: "error.DatabaseError", severity: "error" };
    default:
      return { key: "error.Unknown", severity: "error" };
  }
}

/**
 * F27 — Maps any account-BC mutation error (add / update / delete / deletion-summary)
 * to an i18n key + interpolation vars. Pure function, no React, no useTranslation.
 *
 * Covers the account-BC mutation surface (add / update / delete and the
 * pre-deletion summary lookup) and the move to another profile. Lists the reachable
 * codes and falls back to `error.Unknown` for the rest of the BC-wide union.
 */
export function accountMutationErrorToI18n(err: AccountError | ProfileMoveError): I18nMessage {
  switch (err.code) {
    case "InvalidCurrency":
      return { key: "error.InvalidCurrency", vars: { currency: err.currency } };
    // ACC-041 — the account's country or wrapper it cannot take.
    case "InvalidCountry":
      return { key: "error.InvalidCountry", vars: { country: err.country } };
    case "ArchivedAccount":
      return archivedAccountToI18n(err);
    case "WrapperNotAvailable":
      return { key: "error.WrapperNotAvailable", vars: { wrapper: err.wrapper } };
    case "NameEmpty":
    case "AccountNotFound":
    case "NameAlreadyExists":
    // ACC-060 / ACC-064 — an account still holding something, a name an archived one has.
    case "AccountNotEmpty":
    // ACC-019B — a transfer recorded since the deletion was asked.
    case "AccountHasTransfers":
    case "NameOfArchivedAccount":
    // ACC-002A — an account's currency is fixed once created.
    case "CurrencyNotChangeable":
    case "DatabaseError":
    // PFL-021 / PFL-031 / PFL-033 — the profile given, or a move it cannot make.
    case "ProfileNotFound":
    case "TransferAcrossProfiles":
      return { key: `error.${err.code}` };
    default:
      return { key: "error.Unknown" };
  }
}

/**
 * PMV-021/022/034/040 — a value in micros as a 2-decimal display string. The
 * currency is a separate field the dialog renders alongside it, never combined
 * here: a row is in its account's currency (PMV-034), the total in the
 * report's reference currency (PMV-040).
 */
export function formatPriceMovementValue(micros: number): string {
  return microToFormatted(micros, 2);
}

/**
 * PMV-024 — a movement as a signed percentage. `null` renders as an em dash:
 * the backend decides whether a proportion exists at all (unmoved PMV-031/045,
 * or a non-positive earlier value PMV-025/044), and the presentation never
 * re-derives that judgement from the two values.
 */
export function formatPriceMovementPct(microPercent: number | null): string {
  if (microPercent === null) return "—";
  const sign = microPercent >= 0 ? "+" : "";
  return `${sign}${microToFormatted(microPercent, 2)}%`;
}

/**
 * PMV-027/046 — a movement as a signed amount in the currency it is expressed in.
 * `null` renders as an em dash: the backend reports no amount when the two
 * values are equal (PMV-031/045).
 */
export function formatPriceMovementAmount(micros: number | null, currency: string): string {
  if (micros === null) return "—";
  const sign = micros >= 0 ? "+" : "";
  return `${sign}${microToFormatted(micros, 2)} ${currency}`;
}

/**
 * PMV-053 — a value column's observation date in the display locale, or
 * an em dash when that side of the report carries no date. The dates are used
 * exactly as the backend gave them; nothing is compared or derived here.
 */
export function formatPriceMovementDate(isoDate: string | null, locale: string): string {
  return isoDate === null ? "—" : formatIsoDateNumeric(isoDate, locale);
}

/** The label of a wrapper in the window's language: French, German, else English (ACC-040). */
function labelIn(wrapper: Wrapper, language: string): string {
  if (language.startsWith("fr")) return wrapper.label_fr;
  if (language.startsWith("de")) return wrapper.label_de;
  return wrapper.label_en;
}

/**
 * ACC-045/046 — a wrapper as the window names it; a wrapper the lists do not know (ACC-040)
 * is shown by its identifier. Null without a wrapper, and until the lists are read.
 */
export function wrapperLabel(
  lists: WrapperLists | null,
  wrapperId: string | null,
  language: string,
): string | null {
  if (wrapperId === null || lists === null) return null;
  const wrapper = lists.wrappers.find((candidate) => candidate.id === wrapperId);
  return wrapper ? labelIn(wrapper, language) : wrapperId;
}

/**
 * ACC-048 — the wrappers the form suggests to an account of `country` ("" for the portfolio's),
 * in the order the core gives them. The account's `current` wrapper stays offered, so an edit
 * keeps it (ACC-043): after them, or in the place of the country's own that replaces it when
 * both have the same name, so that the name shows once (ACC-S23).
 */
export function wrapperOptions(
  lists: WrapperLists,
  country: string,
  current: string,
  language: string,
): { value: string; label: string }[] {
  const effective = country || lists.portfolio_country;
  const ids =
    lists.offered.find((offer) => offer.country === effective)?.wrapper_ids ?? lists.generic;
  const named = (id: string) => wrapperLabel(lists, id, language) ?? id;
  const replacing = lists.wrappers.find(
    (w) => w.replaces === current && ids.includes(w.id) && named(w.id) === named(current),
  );
  const suggested = replacing
    ? ids.map((id) => (id === replacing.id ? current : id))
    : current === "" || ids.includes(current)
      ? ids
      : [...ids, current];
  return suggested.map((id) => ({ value: id, label: named(id) }));
}

/** A country's name in the window's language, by its two-letter code. */
function countryName(code: string, language: string): string {
  return new Intl.DisplayNames([language], { type: "region" }).of(code) ?? code;
}

/**
 * ACC-045 — the countries the form offers, every one, in the form's order (ADR-027): the
 * portfolio's first (value "", the account takes the portfolio's, ACC-041), named in `country`
 * for its label; then the countries with a list of their own; then the others.
 */
export function countryOptions(
  lists: WrapperLists,
  language: string,
): { value: string; label: string; country: string }[] {
  return countriesInFormOrder(
    lists.countries,
    lists.portfolio_country,
    lists.wrappers.map((wrapper) => wrapper.country),
  ).map((code) => {
    const name = countryName(code, language);
    return { value: code === lists.portfolio_country ? "" : code, label: name, country: name };
  });
}

/** #515 (the validated mock), CBM-014 — under the method, the country it was preselected from. */
export function impliedCostBasisHint(implied: ImpliedCostBasis, language: string): I18nMessage {
  const country = countryName(implied.country, language);
  return implied.method === "Fifo"
    ? { key: "account.form_cost_basis_implied_fifo", vars: { country } }
    : { key: "account.form_cost_basis_implied_weighted_average", vars: { country } };
}

/**
 * PFL-011 / PFL-023 — the profiles as the account form's choices; the default profile, unnamed
 * until renamed, reads as `defaultName` (the window's language).
 */
export function profileOptions(
  profiles: ProfileSummary[],
  defaultName: string,
): { value: string; label: string }[] {
  return profiles.map((summary) => ({
    value: summary.profile.id,
    label: summary.profile.name ?? defaultName,
  }));
}

/**
 * #767 (the validated mock) — an edited account changes profile: it moves with its whole
 * history, and the profile it leaves no longer counts it (PFL-031).
 */
export function profileMoveWarning(
  move: { from: Profile | null; to: Profile | null },
  defaultName: string,
): I18nMessage {
  return {
    key: "account.form_profile_move_warning",
    vars: {
      to: move.to?.name ?? defaultName,
      from: move.from?.name ?? defaultName,
    },
  };
}

/** ACC-019 — what an account with a history loses with it, each kind only when there is some. */
export function lostWithHistory(summary: AccountDeletionSummary): { key: string; count: number }[] {
  return [
    { key: "account.delete_history_holdings", count: summary.holding_count },
    { key: "account.delete_history_transactions", count: summary.transaction_count },
    { key: "account.delete_history_fee_schedules", count: summary.fee_schedule_count },
  ].filter(({ count }) => count > 0);
}
