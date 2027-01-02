# The window — its screens and their mocks

The window's description is its validated mocks, one folder per issue in
[`folioneer/folioneer-design`](https://github.com/folioneer/folioneer-design)
(`docs/workflow.md` § Design proposal). This index finds them: one heading per screen,
named as its E2E screenshot (`e2e/helpers/screenshot.ts`; each pull request's
comment shows them), with the mocks that set it — latest first, issue and folder —
and the spec rules it shows. A screen no screenshot covers yet is named by what it
shows, and says so.

A window rule that leaves a spec cites its screen here (`docs/spec/README.md`); a new
validated mock joins its screen as `docs/workflow.md` § Design proposal says.

## accounts-list

An archived account is listed only while "Show archived accounts" is ticked (off at first,
remembered on this computer): dimmed, with its chip, its edit disabled, and the
action that unarchives it in place of the one that archives. When every account is archived and
hidden, the list says so.

A row is one line. Its actions come first: the handle, the edit, then a "…" list that names the
archiving and the deletion.

An account with a history is deleted once its box is ticked, under what is lost: each count only
when there is some. One with transfers opens the list of those to delete first instead, each
with its date, its asset or the cash, and the other account, which it says to unarchive first when
it is archived. One never used has a short confirmation.

The user orders the accounts: a row is dragged by its handle, or the selected one moves by one
place with Alt and the up or down arrow. Escape cancels a drag. No heading sorts. Nothing moves, and no
handle shows, while a holder filters the list, nor in the demo.

The total's count of outdated prices ("1 outdated price" / "N outdated prices") is a button,
absent at zero. It opens the list of those
prices: each one's account, asset, value in the account's currency (its cost when no rate
converts it), date and age in days. A line, by a click or the keyboard, opens its account's page
on the holding.

- Mocks: #1635 `1635/` (the transfers to delete first, the history lost), #1634 `1634/` (the actions first, one line a row), #1389 `1389/` (the handles, an account being moved, no sort), #1335 `1335/` (the outdated prices' chip and list), #1223 `1223/` (the archived accounts, the dialog and its refusal), #769 `769/` (holder column), #767 `767/` (one profile, the switcher), #405
  `405/` (no update frequency), #386 `386/` (an account an AI agent created, its robot since gone), #1380 `1380/` (no mark
  after the name).
- Rules: ACC-007 to ACC-014, ACC-023, ACC-024, ACC-030 to ACC-033, ACC-046; the core's
  ACC-060 to ACC-065, MKT-115, MKT-130, MKT-133, MKT-181, MKT-206 and MKT-209.

## account-form

No E2E screenshot yet: the create and edit dialogs of an account.

An account that carries the generic wrapper its country's own replaces keeps it: where the two
have the same name, the list offers it in the own one's place, so the name shows once.

- Mocks: #769 `769/` (holder), #767 `767/` (profile, the move warning), #515 `515/`
  (cost basis method), #405 `405/` (no update frequency).
- Rules: ACC-016, ACC-017, ACC-026, ACC-045, ACC-048; the core's CBM-011A, CBM-030 and
  PFL-031 (their window part is the mocks).

## account-details-holdings

The page of an archived account says that it is archived, with the action that unarchives it,
and offers no other that records; its performance and its journals stay, the
journals offering neither edit nor deletion. No form offers an archived account.

For an account an AI agent created, the header ends with a line that names the agent and the
time its session started; the owner's accounts have none.

- Mocks: #1601 `1601/` (a holding with no price), #1600 `1600/` (a holding in another currency), #1380 `1380/` (who created the account), #1223 `1223/` (an archived account), #878 `878/` (a reported split marked as handled, from its warning), #993 `993/`
  (the row's fraction action), #1528 `1528/` (the rows, their list of actions, the prices window), #1546 `1546/` (a closed position's actions), #864 `864/` (of this mock, only the header's Global Value), #734 `734/` (the header), #551 `551/` (a removal on the row),
  #529 `529/` (a split the provider reports), #515 `515/` (a holding's lots).
- Rules: ACD-010 to ACD-012, ACD-034 to ACD-042, ACD-047 to ACD-052, ACD-059; DIV-013; FEE-074 to FEE-076; MKT-070, MKT-140, MKT-142, MKT-158, MKT-190, MKT-207, MKT-222, MKT-231, MKT-235; AGT-069.
- Variants: `account-details-holdings-scrolled`, `account-details-refresh`.

## account-details-cash

- Mocks: #1671 `1671/` (no cash yet: where it is entered), #1626 `1626/` (the cash row's balance), #1528 `1528/` (the cash row's list), #864 `864/` (the header).
- Rules: CSH-019, CSH-091 to CSH-098, CSH-110.

## account-details-dividend

- Mocks: #734 `734/` (the form: same currency, a refusal), #1451 `1451/` (the currency of the
  amount, asked between two currencies, at the recording and at the correction).
- Rules: DIV-026, DIV-029, DIV-040 to DIV-042, DIV-044, DIV-050, DIV-072.

## account-details-split

- Mocks: #878 `878/` (the splits marked as handled, each with the action that shows its
  warning again); #529 `529/` (the provider's split notice); #525 `525/` (a fraction sold
  for cash, its summary).
- Rules: SPL-040, SPL-060, SPL-061, SPL-064; FRA-024, FRA-024B, FRA-025, FRA-031 (the
  fraction sold with the split, on its own date, previewed; a correction carries no
  fraction); MKT-236.

## account-details-fraction

- Mocks: #993 `993/` (the row's action, the form with the operation it belongs to and
  its summary).
- Rules: FRA-010, FRA-011, FRA-013, FRA-013A, FRA-025A (a fraction sold for cash recorded
  on its own from its holding's row, naming its operation among those the core offers,
  previewed; a refusal is the core's).

## account-details-management-fee

- Mocks: #876 `876/` (the fee schedule's annual rate: what it takes each period, the
  warning of a rate unusually low).
- Rules: FEE-011, FEE-020 to FEE-036, FEE-052 to FEE-064.
- Variant: `account-details-management-fee-by-quantity`.

## account-performance-past-year

- Mocks: #1601 `1601/` (a holding with no price, counted at its cost).
- An archived account's page opens on the year of its latest transaction, where its rows end;
  empty, it offers no transaction to add, nor does the portfolio's page with that account chosen.
- Rules: PRF-010 to PRF-016, PRF-028, PRF-036 to PRF-053, PRF-060, PRF-072 to PRF-075, PRF-088.

## global-performance

No E2E screenshot yet: the performance of the whole portfolio, or of a chosen account or asset.

- Mocks: #1601 `1601/` (a holding with no price, counted at its cost), #1407 `1407/` (the
  selectors on a choice without data).
- Rules: PRF-028, GPF-010, GPF-011, GPF-014 to GPF-016.

## account-import-pick-file

- Mocks: #503 `503/` (pick a file, a new mapper, a mismatch, a mapper file refused).
- Rules: IMP-020D, IMP-060 to IMP-064.

## account-import-preview

- Mocks: #1622 `1622/` (a row refused for lack of cash), #504 `504/` (the preview, the same file
  again).
- Rules: IMP-036B, IMP-036D, IMP-051B, IMP-065, IMP-066, IMP-068.

## account-import-create-asset

- Mocks: #504 `504/` (an unknown asset).
- Rules: IMP-052, IMP-052A, IMP-067.

## account-import-journal

- Mocks: #1681 `1681/` (the decimals of its figures, as on every screen), #504 `504/` (the journal).
- Rules: IMP-054, NUM-014.

## free-shares-transactions

- Mocks: #525 `525/` (the shares delivered, a fraction sold for cash, the summary).
- Rules: FSD-020, FSD-021, FSD-025, FSD-026, FSD-040, FSD-041, FSD-050, FSD-051; FRA-024,
  FRA-024A, FRA-024B, FRA-025, FRA-031 (the shares delivered and the fraction sold with
  them, previewed; a correction carries no fraction).

## purchase-form

No E2E screenshot yet: a purchase, from a holding row or as a new transaction; the same
refusal and its deposit in `transaction-edit-form`.

- Mocks: #1679 `1679/` (refused for lack of cash, the deposit it leads to, the purchase found again).
- Rules: CSH-081, CSH-081A.

## transaction-edit-form

No E2E screenshot yet: a purchase, a sale, a fraction or an opening balance corrected from a
journal; its account and its asset are named, not changed.

- Mocks: #1152 `1152/` (a purchase, an opening balance); #1391 `1391/` (an opening balance's rate).
- Rules: TRX-014, TRX-032, TRX-051, TRX-061, TRX-063, TRX-067; SEL-051; FRA-030.

## open-balance-form

- Mocks: #1391 `1391/` (another currency, without its rate, the account's currency).
- Rules: TRX-014, TRX-015, TRX-042, TRX-044 to TRX-047, TRX-051, TRX-053, TRX-057, TRX-058, TRX-065.

## transfer-form

No E2E screenshot yet: a transfer from a holding row, and in the journals.

- Mocks: #511 `511/` (the form, between currencies, the journals).
- Rules: TRF-050 to TRF-057.

## cash-transfer-form

Cash moved to another account, from the Cash row's action after Withdraw (shown while the
portfolio has another account and the account holds cash); corrected from either of its
sides in a journal, in the same form — the mocks draw the row and the form only.

- Mocks: #619 `619/` (the Cash row's action, the form, between currencies).
- Rules: TRF-070 to TRF-075, TRF-072B (what the receiving account gets and every refusal,
  previewed by the core), TRF-077.

## account-fee-form

No E2E screenshot yet: the fees a bank takes from an account, from the Cash row's action after
Withdraw (disabled while the account holds no cash); corrected and removed from a journal. The
form opens with the note of the last one recorded in the account on this computer, none when it
had none. In the account's journal, the note of any transaction that has one reads on a line of
its own under it, and the Type column is wide enough for a type to read on one line.

- Mocks: #1226 `1226/` (the Cash row's action, the form, the journal).
- Rules: AFE-010 to AFE-030, TXL-060.

## share-exchange-form

No E2E screenshot yet: a merger, an acquisition or a spin-off from a holding row, corrected and
removed from the journals, each part naming the asset on its other side.

- Mocks: #521 `521/` (the row's action, the form with and without a cash part, the journals,
  the delete confirmation, the spin-off of #524); #525's design note (a fraction of the
  shares received sold for cash: the same three fields as free shares, under the cash part,
  not drawn again).
- Rules: SHX-010 to SHX-012, SHX-010B, SHX-012A (what the form refuses), SHX-030, SHX-030A,
  SHX-030B, SHX-040, SHX-040A, SHX-050, SHX-052, SHX-052A (the summary and the journal);
  FRA-024, FRA-024A, FRA-024B, FRA-025, FRA-031 (the shares delivered and the fraction sold
  with them, previewed; a correction carries no fraction).

## fraction-in-the-journal

No E2E screenshot yet: a Fraction in the journals, corrected as a sale, and a line of an
operation of several lines deleted alone or with its whole operation.

- Mocks: #1602 `1602/` (the transaction named above the question), #525 `525/` (the journal, the
  delete confirmation).
- Rules: FRA-020 (the cash it brings in), FRA-030, FRA-040, FRA-041, FRA-052.

## account-details-return-of-capital

No E2E screenshot yet: a return of capital recorded from the account's header, and
corrected from the journal's pencil.

- Mocks: #554 `554/` (the header's button, the form: same currency, a refusal), #1451 `1451/`
  (the currency of the total, at the recording and at the correction).
- Rules: ROC-010, ROC-030; TRX-062, TRX-063 (the correction follows the draft check).

## return-of-capital-in-the-journal

No E2E screenshot yet: a return of capital in the journals.

- Mocks: #848 `848/` (the journal, an asset's transactions).
- Rules: ROC-050 (its row).

## write-off-form

No E2E screenshot yet: a removal without proceeds.

- Mocks: #551 `551/` (the form, lost shares, a refusal, the row).
- Rules: WOF-050 to WOF-059.

## assets-list

- Mocks: #1541 `1541/` (the label beside the name), #1628 `1628/` (the last price, the quantity held, one-line rows), #1546 `1546/` (the prices window, without the history to fill).
- Rules: CSH-015, CSH-016, AST-045, AST-046, MKT-070, MKT-070A, MKT-075A.
- The window's own (ADR-027): the text search over the page, the assets held shown alone and the archived ones shown on
  demand hide rows of the list the core returned; the page shows no total.

## asset-edit-modal

- Mocks: #1670 `1670/` (what an ISIN is), #1598 `1598/` (what to correct, under each field; the same in a new asset's form).
- Rules: AST-014, AST-021, AST-038 to AST-043.

## asset-web-lookup

- Mocks: #1670 `1670/` (what a search by name does not find).
- Rules: WEB-010 to WEB-047.

## currency-pairs

- Mocks: none yet.
- Rules: FXR-012 to FXR-036, FXR-051 to FXR-055, FXR-075, FXR-090, FXR-091, FXR-110.

## price-movement-dialog

- Mocks: #1333 `1333/` (what moved, and nothing moved with a partial account).
- Rules: PMV-010 to PMV-061.

## unpriced-prices-modal

- Mocks: none yet.
- Rules: MKT-170 to MKT-172.

## price-history-backfill-unresolved-ticker

- Mocks: none yet.
- Rules: MKT-196.

## price-provider-on

- Mocks: #568 `568/` (the Prices section, its notice).
- Rules: SPF-010, SPF-052, SPF-060, SPF-061.
- Variants: `price-provider-off`, `price-provider-notice`, `scheduled-fetch-settings`.

## settings-general

No E2E screenshot yet: the General section of the Settings dialog.

- Mocks: #1030 `1030/` ("First steps" back in the menu, not drawn), #505 `505/` (the
  portfolio country, "Open the welcome"), #568 `568/` (the dialog's sections).
- Rules: FXR-129 to FXR-131, ACC-041A, ACC-041E; the countries in the account form's order
  (ACC-045).

## settings-agents

No E2E screenshot yet: the AI agents section of the Settings dialog. Once AI agents are allowed,
it says how to connect each client, with this computer's path to Folioneer. Claude Desktop's tab
names first the file of this version that connects it, when Folioneer is installed where that
file looks for it (the Windows installer, the `.deb`).

- Mocks: #865 `865/` (one tab per client).
- Rules: AGT-010, AGT-022, AGT-023.

## profiles

No E2E screenshot yet: the profile switcher in the header and the profiles overview.

- Mocks: #1308 `1308/` (another profile, or the one in use deleted, while an AI agent is
  connected), #768 `768/` (the overview), #767 `767/` (the switcher, managing profiles).
- A profile's archived accounts are counted beside its accounts where profiles are managed.
- While an AI agent is connected, another profile is confirmed before it is chosen, from the
  header or the overview, and so is the profile in use before it is deleted: the dialog names
  the AI agents it disconnects. With none connected nothing is asked.
- Rules: the core's PFL-032, PFL-040, PFL-055, AGT-100B, AGT-100D (their window part is the mocks).

## agent-session

No E2E screenshot yet: an AI agent's connection, its session and its request dialogs.

- Mocks: #770 `770/` (the profile chosen at approval), #513 `513/` (a replacement
  request), #386 `386/` (connection, session), #1225 `1225/` (an archiving request),
  #1443 `1443/` (the amount a dividend or a return of capital brought, in a request).
- Rules: AGT-022, AGT-023, AGT-033, AGT-034, AGT-036, AGT-039, AGT-044, AGT-045,
  AGT-054, AGT-083, AGT-084, AGT-089, AGT-092, AGT-111.

## your-data

- Mocks: #508 `508/` (the backup: saved, the copies kept, the comparison before a restore,
  restored, refused, in the demo), #506 `506/` (Explore the demo, under the export), #509
  `509/` (the export: done, failed).
- Rules: BAK-010 to BAK-013, BAK-020 to BAK-023, BAK-027, BAK-030, BAK-034; DEM-011, DEM-016, DEM-022.

## first-steps

- Mocks: #508 `508/` (the backup step), #1030 `1030/` (the drawer's entry and its count, the page, a step done),
  #1556 `1556/` (an AI agent on its own line of the holdings step), #1680 `1680/` (that line in the account step
  while there is no account), #1671 `1671/` (the available cash).
- Rules: FST-010 to FST-014, FST-020 to FST-022; the entry hidden or finished is the
  window's own, on this computer.
- Variant: `first-steps-progress` (#1030 `1030/`, two steps done).

## welcome

- Mocks: #505 `505/` (the two ways in; the three settings to start), #1032 `1032/` (the link to the
  guide, on the first step), #1556 `1556/` (the sentence on AI agents, with nothing to press).
- Rules: ACC-041A, ACC-041H, DEM-011, DEM-011A; the welcome's own window part is the mocks.
- Variant: `welcome-essentials` (#505 `505/`, the three settings).

## demo

- Mocks: #506 `506/` (the accounts in the demo, the banner, the header with the theme only).
- Rules: DEM-010A, DEM-012, DEM-013, DEM-016, DEM-020, DEM-021, DEM-023A, DEM-032.

## whats-new

No E2E screenshot yet.

- Mocks: #674 `674/` (each change's application area).
- Rules: WNW-010 to WNW-092.

## update-banner

No E2E screenshot yet: the update banner and the manual check.

- Mocks: #873 `873/` (available again, check failed, install failed, ready kept), #1125 `1125/`
  (a failed download, reported).
- Rules: REP-015.

## blocked-start

No E2E screenshot yet: the portfolio could not be opened.

- Mocks: #1125 `1125/` (a portfolio too recent, its restore to confirm, refused, without a copy;
  a portfolio that could not be opened; the return to the previous version, its installation,
  failed, by hand; the line after a restore, after a return).
- Rules: UPD-018, UPD-034, UPD-040 to UPD-042, UPD-045 to UPD-048, BAK-029, BAK-033.
- The window's own: a version that is not known is called "a newer version" or "an earlier
  version"; the error, as the log has it, is under "Technical details", closed at first. A backup
  file is summed up in the confirmation, a copy on the page. The lines after a restore and
  after a failed update are shown under the header until they are closed, and not at the next
  start. A version downloaded by the automatic return shows no percentage; one the user asked for
  does. The download page opens in French for a window in French, else in English.

## build-name

No E2E screenshot yet: the drawer's footer and About.

- Mocks: #1031 `1031/` (the drawer, About).
- Rules: UPD-030.
- The window's own: a build of a distribution channel shows its channel's name after its
  version, in the drawer's footer ("Version: 0.29.0 · Alpha", on a second line when the
  drawer is collapsed) and as a chip in About; a build of none shows its version alone.

## problem-report

- Mocks: #1031 `1031/` (empty, written, values shown, opened, not opened, copied, no log), #1125
  `1125/` (about an update), #1032 `1032/` (the link to the guide).
- Rules: REP-010 to REP-022, REP-030 to REP-036.
- The window's own: opened from the drawer, above Settings, and from About; every action waits
  for a text; after a choice, it says what to do if nothing opened. About an update, it is opened
  from a blocked start, the line after a failed update or a restore, and the update banner; what
  happened is under the build, a fact a line, and no action waits for a text.
