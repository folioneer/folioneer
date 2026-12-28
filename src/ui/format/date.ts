/**
 * Today as the user lives it: the local calendar day as `YYYY-MM-DD`. The one definition
 * of "today" for every date the interface proposes or checks — the UTC day is yesterday
 * between local midnight and the UTC offset.
 */
export function todayIso(now: Date = new Date()): string {
  const month = String(now.getMonth() + 1).padStart(2, "0");
  const day = String(now.getDate()).padStart(2, "0");
  return `${now.getFullYear()}-${month}-${day}`;
}

/**
 * Format an ISO date (YYYY-MM-DD) as a locale-numeric date — e.g. `14/06/2026`
 * for `fr`, `6/14/2026` for `en`. Anchored at noon so the rendered day never
 * shifts under a timezone offset. Returns the raw input unchanged if it does not
 * parse. Lives under `ui/format/` as a cross-feature primitive (not feature-owned).
 */
export function formatIsoDateNumeric(isoDate: string, locale: string): string {
  const date = new Date(`${isoDate}T12:00:00`);
  return Number.isNaN(date.getTime()) ? isoDate : new Intl.DateTimeFormat(locale).format(date);
}

/** Formats an ISO date as its day and its short month, the year left out ("18 Oct"). */
export function formatIsoDayMonth(isoDate: string, locale: string): string {
  const date = new Date(`${isoDate}T12:00:00`);
  return Number.isNaN(date.getTime())
    ? isoDate
    : new Intl.DateTimeFormat(locale, { day: "numeric", month: "short" }).format(date);
}

/**
 * Format an ISO date (YYYY-MM-DD) as a locale medium date — e.g. `15 Jul 2022` for
 * `en-GB`, `15 juil. 2022` for `fr`. Anchored at noon like `formatIsoDateNumeric`;
 * returns the raw input unchanged if it does not parse.
 */
export function formatIsoDateMedium(isoDate: string, locale: string): string {
  const date = new Date(`${isoDate}T12:00:00`);
  return Number.isNaN(date.getTime())
    ? isoDate
    : new Intl.DateTimeFormat(locale, { dateStyle: "medium" }).format(date);
}

/**
 * Format an ISO date-time (YYYY-MM-DDTHH:MM:SS) as a locale medium date +
 * short time — e.g. `12 juil. 2026, 19:00` for `fr`. Returns the raw input
 * unchanged if it does not parse.
 */
export function formatIsoDateTime(isoDateTime: string, locale: string): string {
  const date = new Date(isoDateTime);
  return Number.isNaN(date.getTime())
    ? isoDateTime
    : new Intl.DateTimeFormat(locale, { dateStyle: "medium", timeStyle: "short" }).format(date);
}

/**
 * Format an ISO date (YYYY-MM-DD) in full — e.g. `12 décembre 2026` for `fr`. Anchored at noon
 * like `formatIsoDateNumeric`; returns the raw input unchanged if it does not parse.
 */
export function formatIsoDateLong(isoDate: string, locale: string): string {
  const date = new Date(`${isoDate}T12:00:00`);
  return Number.isNaN(date.getTime())
    ? isoDate
    : new Intl.DateTimeFormat(locale, { dateStyle: "long" }).format(date);
}

/**
 * Format the day of an ISO date-time in full, as this computer's clock has it — e.g.
 * `12 janvier 2027` for `fr`. Returns the raw input unchanged if it does not parse.
 */
export function formatIsoDateTimeDayLong(isoDateTime: string, locale: string): string {
  const date = new Date(isoDateTime);
  return Number.isNaN(date.getTime())
    ? isoDateTime
    : new Intl.DateTimeFormat(locale, { dateStyle: "long" }).format(date);
}

/**
 * Format an ISO date-time in full — e.g. `10 décembre 2026 à 18:02` for `fr`. Returns the raw
 * input unchanged if it does not parse.
 */
export function formatIsoDateTimeLong(isoDateTime: string, locale: string): string {
  const date = new Date(isoDateTime);
  return Number.isNaN(date.getTime())
    ? isoDateTime
    : new Intl.DateTimeFormat(locale, { dateStyle: "long", timeStyle: "short" }).format(date);
}

/**
 * Format an ISO date-time as the locale's short time — `14:32` for `fr`, `2:32 PM` for
 * `en`. Returns the raw input unchanged if it does not parse.
 */
export function formatIsoTime(isoDateTime: string, locale: string): string {
  const date = new Date(isoDateTime);
  return Number.isNaN(date.getTime())
    ? isoDateTime
    : new Intl.DateTimeFormat(locale, { timeStyle: "short" }).format(date);
}
