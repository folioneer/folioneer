import assert from "node:assert";
import { browser } from "@wdio/globals";

export async function seedCategory(label: string): Promise<string> {
  const cat = (await browser.execute(async (lbl: string) => {
    // @ts-expect-error __TAURI_INTERNALS__ injected by Tauri WebView
    return window.__TAURI_INTERNALS__
      .invoke("add_category", { label: lbl })
      .catch((err: unknown) => ({ __error: String(err) }));
  }, label)) as { id: string };
  assert.ok(!("__error" in cat), `seedCategory failed: ${JSON.stringify(cat)}`);
  return cat.id;
}

export async function seedAccount(
  name: string,
  currency = "EUR",
  managementFeesEnabled = false,
): Promise<string> {
  const acc = (await browser.execute(
    async (n: string, c: string, fees: boolean) => {
      // @ts-expect-error __TAURI_INTERNALS__ injected by Tauri WebView
      return window.__TAURI_INTERNALS__
        .invoke("add_account", {
          dto: {
            name: n,
            currency: c,
            management_fees_enabled: fees,
            bank_name: "",
          },
        })
        .catch((err: unknown) => ({ __error: String(err) }));
    },
    name,
    currency,
    managementFeesEnabled,
  )) as { id: string };
  assert.ok(!("__error" in acc), `seedAccount failed: ${JSON.stringify(acc)}`);
  return acc.id;
}

export async function seedAsset(
  name: string,
  categoryId: string,
  options?: { reference?: string; assetClass?: string },
): Promise<string> {
  const reference = options?.reference ?? name.toUpperCase().replace(/[^A-Z0-9]+/g, "-");
  const assetClass = options?.assetClass ?? "Stocks";
  const asset = (await browser.execute(
    async (n: string, ref: string, catId: string, cls: string) => {
      // @ts-expect-error __TAURI_INTERNALS__ injected by Tauri WebView
      return window.__TAURI_INTERNALS__
        .invoke("add_asset", {
          dto: {
            name: n,
            reference: ref,
            class: cls,
            category_id: catId,
            currency: "EUR",
            risk_level: 3,
            interest_bearing: false,
          },
        })
        .catch((err: unknown) => ({ __error: String(err) }));
    },
    name,
    reference,
    categoryId,
    assetClass,
  )) as { id: string };
  assert.ok(!("__error" in asset), `seedAsset failed: ${JSON.stringify(asset)}`);
  return asset.id;
}

/** Saves the import mapper of `e2e/account_import/broker.csv` (IMP-020); returns its id. */
export async function seedImportMapper(provider: string): Promise<string> {
  const mapper = (await browser.execute(async (name: string) => {
    // @ts-expect-error __TAURI_INTERNALS__ injected by Tauri WebView
    return window.__TAURI_INTERNALS__
      .invoke("save_import_mapper", {
        mapperId: null,
        draft: {
          info: { provider: name },
          separator: "Semicolon",
          decimal_mark: "Dot",
          date_format: "DayMonthYear",
          encoding: "Utf8",
          columns: {
            date: "Date",
            operation: "Operation",
            isin: null,
            reference: null,
            name: "Name",
            quantity: "Quantity",
            unit_price: "Price",
            gross_amount: null,
            fees: "Fees",
            net_amount: "Net",
            currency: null,
          },
          operation_types: [
            { label: "Deposit", transaction_type: "Deposit" },
            { label: "Buy", transaction_type: "Purchase" },
            { label: "Sale", transaction_type: "Sale" },
            { label: "DIVISION", transaction_type: "NotImported" },
          ],
          asset_matches: [],
        },
      })
      .catch((err: unknown) => ({ __error: String(err) }));
  }, provider)) as { id: string };
  assert.ok(!("__error" in mapper), `seedImportMapper failed: ${JSON.stringify(mapper)}`);
  return mapper.id;
}

/**
 * Records a cash deposit on the given account (CSH-022). Used both as a
 * dedicated seed helper for cash flows and internally by `seedBuy` to satisfy
 * the CSH-041 "buy needs cash" guard.
 */
export async function seedDeposit(
  accountId: string,
  date: string,
  amountMicros: number,
): Promise<void> {
  const result = (await browser.execute(
    async (accId: string, d: string, amt: number) => {
      // @ts-expect-error __TAURI_INTERNALS__ injected by Tauri WebView
      return window.__TAURI_INTERNALS__
        .invoke("record_deposit", {
          dto: {
            account_id: accId,
            date: d,
            amount_micros: amt,
            note: "",
          },
        })
        .catch((err: unknown) => ({ __error: String(err) }));
    },
    accountId,
    date,
    amountMicros,
  )) as { id?: string; __error?: string };
  assert.ok(!("__error" in result), `seedDeposit failed: ${JSON.stringify(result)}`);
}

export async function seedBuy(
  accountId: string,
  assetId: string,
  date: string,
  quantity: number,
): Promise<void> {
  // CSH-041 — buy now needs sufficient cash on the account. Seed a large
  // deposit on the day before the buy so any seedBuy callsite keeps working
  // without forcing every test to thread a deposit through manually.
  const cashSeedDate = new Date(`${date}T00:00:00Z`);
  cashSeedDate.setUTCDate(cashSeedDate.getUTCDate() - 1);
  const depositDate = cashSeedDate.toISOString().slice(0, 10);
  await seedDeposit(accountId, depositDate, 1_000_000_000_000);

  const result = (await browser.execute(
    async (accId: string, astId: string, d: string, qty: number) => {
      // @ts-expect-error __TAURI_INTERNALS__ injected by Tauri WebView
      return window.__TAURI_INTERNALS__
        .invoke("buy_holding", {
          dto: {
            account_id: accId,
            asset_id: astId,
            date: d,
            quantity: String(qty / 1_000_000),
            unit_price: 100_000_000,
            exchange_rate: 1_000_000,
            fees: 0,
            total_amount: null,
            note: "",
          },
        })
        .catch((err: unknown) => ({ __error: String(err) }));
    },
    accountId,
    assetId,
    date,
    quantity,
  )) as { id?: string; __error?: string };
  assert.ok(!("__error" in result), `seedBuy failed: ${JSON.stringify(result)}`);
}

/**
 * Records a split via IPC (`record_split`), without a fraction sold, and returns its
 * line's id — the operation a later Fraction may name (FRA-013A).
 *
 * @param accountId   - account holding the asset
 * @param assetId     - the split asset (must be held, SPL-012)
 * @param date        - ISO 8601 date string (e.g. "2020-09-10")
 * @param factorMicro - the split factor in micros (2-for-1 → 2_000_000)
 */
export async function seedSplit(
  accountId: string,
  assetId: string,
  date: string,
  factorMicro: number,
): Promise<string> {
  const result = (await browser.execute(
    async (accId: string, astId: string, d: string, factor: number) => {
      // @ts-expect-error __TAURI_INTERNALS__ injected by Tauri WebView
      return window.__TAURI_INTERNALS__
        .invoke("record_split", {
          dto: {
            account_id: accId,
            asset_id: astId,
            date: d,
            factor,
            note: null,
            fraction: null,
          },
        })
        .catch((err: unknown) => ({ __error: String(err) }));
    },
    accountId,
    assetId,
    date,
    factorMicro,
  )) as { id?: string; __error?: string };
  assert.ok(result.id, `seedSplit failed: ${JSON.stringify(result)}`);
  return result.id;
}

/**
 * Records a cash dividend via IPC (`record_dividend`). Used so dividend E2E can
 * exercise the happy path without driving the asset ComboboxField, which cannot
 * be automated in WebKitGTK (ADR 007 — docs/adr/007-e2e-combobox-boundary.md).
 *
 * The exchange rate is fixed at 1:1, so this helper only covers dividends whose
 * paying-asset currency equals the account currency. A foreign-currency dividend
 * test would extend it with a rate parameter when that case is actually needed.
 *
 * @param accountId    - account receiving the dividend
 * @param assetId      - the held paying asset (must have quantity > 0, DIV-011)
 * @param date         - ISO 8601 date string (e.g. "2020-06-15")
 * @param amountMicros - net dividend amount in the (same) account currency, i64 micros
 */
export async function seedDividend(
  accountId: string,
  assetId: string,
  date: string,
  amountMicros: number,
): Promise<void> {
  const result = (await browser.execute(
    async (accId: string, astId: string, d: string, amount: number) => {
      // @ts-expect-error __TAURI_INTERNALS__ injected by Tauri WebView
      return window.__TAURI_INTERNALS__
        .invoke("record_dividend", {
          dto: {
            account_id: accId,
            asset_id: astId,
            date: d,
            amount_micros: amount,
            exchange_rate: 1_000_000,
            note: "",
          },
        })
        .catch((err: unknown) => ({ __error: String(err) }));
    },
    accountId,
    assetId,
    date,
    amountMicros,
  )) as { id?: string; __error?: string };
  assert.ok(!("__error" in result), `seedDividend failed: ${JSON.stringify(result)}`);
}

/**
 * Records a manual asset price via IPC (`record_asset_price`). The written
 * record carries source=Manual (MKT-101).
 *
 * Argument shape is flat (`{ assetId, date, price }`) — the Tauri command
 * takes positional args, not a `dto` envelope. Other seed helpers wrap in
 * `{ dto: {...} }` because their commands take DTO structs.
 *
 * @param assetId  - UUID of the asset
 * @param date     - ISO 8601 date string (e.g. "2020-01-15")
 * @param price    - human-readable decimal (e.g. 42.5); backend converts to i64 micros
 */
export async function seedAssetPrice(assetId: string, date: string, price: number): Promise<void> {
  const result = (await browser.execute(
    async (astId: string, d: string, p: number) => {
      // @ts-expect-error __TAURI_INTERNALS__ injected by Tauri WebView
      return window.__TAURI_INTERNALS__
        .invoke("record_asset_price", { assetId: astId, date: d, price: p })
        .catch((err: unknown) => ({ __error: String(err) }));
    },
    assetId,
    date,
    price,
  )) as { __error?: string } | null;
  assert.ok(
    !(result !== null && typeof result === "object" && "__error" in result),
    `seedAssetPrice failed: ${JSON.stringify(result)}`,
  );
}

/**
 * Records a manual currency rate via IPC (`record_currency_rate`). The written
 * record carries source=Manual (FXR-025).
 *
 * Argument shape is flat (`{ fromCurrency, toCurrency, date, rate }`) — the
 * Tauri command takes positional args, not a `dto` envelope. Other seed helpers
 * wrap in `{ dto: {...} }` because their commands take DTO structs.
 *
 * @param fromCurrency - ISO 4217 source currency (e.g. "USD")
 * @param toCurrency   - ISO 4217 target currency (e.g. "EUR")
 * @param date         - ISO 8601 date string (e.g. "2020-04-10")
 * @param rate         - human-readable decimal (e.g. 1.08); backend converts to micros
 */
export async function seedCurrencyRate(
  fromCurrency: string,
  toCurrency: string,
  date: string,
  rate: number,
): Promise<void> {
  const result = (await browser.execute(
    async (from: string, to: string, d: string, r: number) => {
      // @ts-expect-error __TAURI_INTERNALS__ injected by Tauri WebView
      return window.__TAURI_INTERNALS__
        .invoke("record_currency_rate", { fromCurrency: from, toCurrency: to, date: d, rate: r })
        .catch((err: unknown) => ({ __error: String(err) }));
    },
    fromCurrency,
    toCurrency,
    date,
    rate,
  )) as { __error?: string } | null;
  assert.ok(
    !(result !== null && typeof result === "object" && "__error" in result),
    `seedCurrencyRate failed: ${JSON.stringify(result)}`,
  );
}

/**
 * Records a cash transfer between two accounts of one currency (TRF-072) and returns the id
 * of its transfer out, the side the sending account's journal shows.
 */
export async function seedCashTransfer(
  fromAccountId: string,
  toAccountId: string,
  date: string,
  amountMicros: number,
): Promise<string> {
  const result = (await browser.execute(
    async (from: string, to: string, d: string, amt: number) => {
      // @ts-expect-error __TAURI_INTERNALS__ injected by Tauri WebView
      return window.__TAURI_INTERNALS__
        .invoke("record_cash_transfer", {
          dto: {
            from_account_id: from,
            to_account_id: to,
            date: d,
            amount_micros: amt,
            exchange_rate: null,
            note: null,
          },
        })
        .catch((err: unknown) => ({ __error: String(err) }));
    },
    fromAccountId,
    toAccountId,
    date,
    amountMicros,
  )) as { id: string; transaction_type: string }[] | { __error: string };
  assert.ok(Array.isArray(result), `seedCashTransfer failed: ${JSON.stringify(result)}`);
  const out = result.find((side) => side.transaction_type === "TransferOut");
  assert.ok(out, `seedCashTransfer returned no transfer out: ${JSON.stringify(result)}`);
  return out.id;
}

/** What the command `name` answers; its refusal fails the test. */
export async function invokeCommand<T>(
  name: string,
  args: Record<string, unknown> = {},
): Promise<T> {
  const answer = await browser.execute(
    async (command: string, given: Record<string, unknown>) => {
      // @ts-expect-error __TAURI_INTERNALS__ injected by Tauri WebView
      return window.__TAURI_INTERNALS__
        .invoke(command, given)
        .then((data: unknown) => ({ data }))
        .catch((err: unknown) => ({ __error: JSON.stringify(err) }));
    },
    name,
    args,
  );
  assert.ok(!("__error" in answer), `${name} failed: ${JSON.stringify(answer)}`);
  return answer.data as T;
}
