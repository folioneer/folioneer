# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.33.0] - 2027-01-02

### Added

- [cash] a new account and the first steps say where to enter the cash it already holds
- [asset] the asset form says what an ISIN is and where to find it
- [import] a row refused for lack of cash says how much there was, and on which date
- [transaction] the question before a deletion names the transaction
- [performance] a holding with no price says that it is counted at its cost
- [holding] a price and a value in another currency than the account's show it
- [cash] an account's cash shows under Current value, no longer under Quantity

### Fixed

- [transaction] scrolling a wide table sideways no longer moves the whole window
- [price] first steps no longer says that nothing is contacted while prices are off
- [price] a crypto asset gets its own price, not that of a fund of the same name
- [price] the price of a session still open is no longer recorded as the day's close
- [transaction] the question before a cash transfer is deleted gives its amount once
- [settings] the figures shown follow a change of language at once
- [account] the holder filter shows from two holders on
- [asset] the assets sort along the alphabet, whatever the case and the accents
- [transaction] an asset's transactions ask for an asset, and a failed read says so
- [price] the list of assets without a price opens above Settings, no longer behind
- [dividend] the total return no longer counts the dividends of shares that are gone
- [cash] a cash line at zero no longer offers a list with nothing to do in it
- an open menu, a calendar and a list of choices stand out from the page

## [0.32.0] - 2026-12-28

### Added

- [holding] a holding's row on one line, its other actions in a list that names them
- gains and money coming in are green, no longer gold
- [holding] an outdated price and a failed fetch say so in one short chip, the reason on hover
- the account journal is filtered by asset and type only, no longer by amount
- the accounts list has no search field any more
- the header no longer shows the date of the last price
- the Assets page marks an archived asset beside its name, without a Status column
- assets are no longer sorted into categories; an earlier backup or export still comes back
- a position no longer carries a note nor its price alarm
- the account's page shows each holding's performance since the start, with no period to choose
- the account's page shows today only, without the field that asked for a past date
- Settings name the file that connects Claude Desktop, for the installations it serves
- The welcome says that an AI agent can fill in the portfolio, and First steps shows it better
- the currency of a dividend or of a return of capital is chosen, not guessed from its rate
- the performance of an asset you no longer hold can be chosen in its account

### Fixed

- [asset] the asset form says under each field what is missing, instead of a disabled button
- a refusal for lack of cash gives the cash on the operation's date, not a balance of another day
- [asset] an unknown ticker is told as such, no longer as a provider that cannot be reached
- an agent refused on the owner's transfer is told that the window corrects it
- a purchase refused for lack of cash says on which date the cash is short
- a typed date closes the calendar, so the next click cannot change it
- [account] the list of countries opens above the form, and a new asset's first click counts
- [account] a country offers its own wrapper once, without the generic one of the same name
- [account] the global value on an account's page carries its currency
- a purchase refused for lack of cash says to record a deposit first
- Add a position can create the asset it is about, and says when no asset matches
- Creating an asset from a purchase keeps the purchase, and offers the web search
- the asset classes and the theme button follow the window's language, and French says « actif »
- an account's performance and journal pages name the account in the header
- an account with no position shows its message whole and says how to add one
- the first start shows the welcome alone, without the release notes
- the first start opens a window wide enough to show the value of the accounts
- an asset that has a transaction keeps its currency
- a split dated when nothing was held says so, instead of the sentence of a sale
- free shares are refused on a date where their asset was not held
- a crypto asset marked as bearing interest is refused everywhere, not only from an agent
- when the disk is full, the start screen no longer also says that there is no copy to restore
- in its first year, an account's year to date starts on its first transaction, not on 1 January
- an account opened today is no longer said to have had more money taken out than put in

## [0.31.0] - 2026-12-26

### Added

- an AI agent records a return of capital, previews it and reads what it lowered
- a return of capital is recorded from the account's header and corrected from the journal
- a return of capital credits the cash and lowers the holding's cost; what goes beyond it is realized
- the accounts list keeps the order you give it, by drag or with Alt and the arrows
- [account] the account's page says which AI agent created it, and the accounts list no longer shows a robot
- [price] the accounts' total opens the list of outdated prices, each leading to its holding
- [price] the price movement report lists only the accounts that moved or are incomplete
- [agent] an AI agent asks you before it archives or unarchives an account
- [account] the account import reads the fees a bank takes from an account
- an AI agent records the fees a bank takes from an account
- a German and a British demo portfolio open for those countries
- [agent] changing profile warns you first, then disconnects your AI agents
- [settings] once AI agents are allowed, the settings show how to connect each AI agent client

### Fixed

- an agent's request to remove a transaction is refused at once when the removal cannot be made
- an agent's request on a dividend or a return of capital shows the amount received and its currency
- a sale's realized result follows a purchase, a split or free shares recorded before it
- the performance pages follow an exchange rate that changes while they are open
- correcting a dividend or a return of capital shows its figures as the other forms do
- an export holding a return of capital reads back with that row left out, not in error
- a transfer removed while the export is written is no longer exported with one side
- a backup that this computer has no room to read is no longer called the portfolio not put aside
- a copy of the portfolio cut short by a crash is deleted by the next one
- the log says a split mark is kept only once it is, and names an error that has no code
- a price refused beside a recorded transaction is told in the log
- previewing the sale of a fraction no longer creates the account's cash line
- an AI agent that previews without naming a tool is told which ones it can preview
- an AI agent is told what a return of capital's preview leaves out
- AI agents record the bank's fee on a cash transfer as an Account Fee, so it counts as a cost
- an AI agent's request to remove a transaction of an archived account is refused, not asked of you
- the portfolio's unrealized gain counts what the exchange rates brought
- a position emptied by a management fee is listed among the closed ones, at the fee's date
- correcting a spin-off no longer shows an average price of 0
- agents and the command line give the exchange rate of a trade or a dividend in another currency
- a position in another currency asks for its exchange rate, and counts for its cost when it has none
- [performance] the account and asset selectors stay when a choice has no data
- a searchable list shows every entry, no longer the first six only
- [rate] recording or correcting an exchange rate shows a sentence, no longer a technical name
- [account] the accounts and the holders come in the same order everywhere, accents and ligatures included
- [agent] the message of a session at its limit names the exchange rates and the accounts too
- [agent] a preview the app cannot work out is refused, and never shows a wrong average price
- [price] the age of a price or a rate counts every day, also when the clocks change
- [rate] a holding bought in another currency keeps its value when no exchange rate is recorded
- [agent] what an AI agent records and its mark are saved together, or nothing is recorded
- the price movement report lists the accounts in the accounts list's order
- [import] a row the account can't take is rejected alone, the others can still be imported
- [import] the preview shows an amount in the currency the file gives
- [transaction] a preview refuses what recording it would refuse
- [agent] a new transfer's preview no longer shows an identifier that will never exist
- [import] a row is no longer rejected for a figure its operation does not use
- [import] a trade tax in another currency is rejected instead of added to the purchase's fees
- [performance] the return of a split asset held in several accounts is true
- [account] the buttons of the accounts table answer to the keyboard
- the demo holds the shares it names, not a hundredth of them
- a line bought and sold back within days shows a return that can be true
- an account of another profile stays out of reach until you choose its profile
- [agent] the messages an AI agent reads name the setting and an unnamed agent as the window does

## [0.30.0] - 2026-12-21

### Added

- [transaction] the fees a bank takes from an account are recorded as account fees
- [performance] the performance of an archived account ends at its last transaction
- [account] an emptied account can be archived: its history is kept and nothing is recorded in it
- [import] a deposit or withdrawal already recorded as a cash transfer is recognised
- [fee] a fee schedule's form says what its annual rate takes each period and warns of a rate unusually low
- [split] a split a price provider reports can be marked as handled in an account, and its warning shown again
- [agent] an AI agent replaces a withdrawal and a deposit with the cash transfer they stand for
- [agent] an AI agent records the cash for a fraction as part of the operation it names

### Fixed

- [price] an asset whose symbol cannot be found is listed among the prices not updated
- [split] a figure too large is refused in the words of the split and cash transfer forms, under its field
- [fee] a fee schedule can start or end on a date to come
- [settings] the list of countries follows the portfolio's country as soon as it is chosen
- [rate] the rate form waits for a date and a rate above zero, and tells a refusal beside its field
- a double click on a confirmation sends its request once
- the examples of accounts in English and German no longer name a French account or broker
- a list of assets, a fee rate or the profiles that cannot be read is told instead of left blank
- [split] the actions of an unrecorded split wrap in a narrow column instead of overflowing
- the welcome screen says where your investments are stored, no longer that nothing is sent
- [transaction] the full-page purchase form says why Save is disabled
- [cash] an interest or a dividend refused for lack of cash says the balance available
- in French, the links to the website open its French pages, whatever the browser's language
- started from a terminal, Folioneer prints only its warnings and errors there
- [agent] an AI agent that corrects a fraction's quantity no longer changes the cash it brought in
- behind a proxy set in Windows, updates, prices and rates go through it

## [0.29.0] - 2026-12-14

### Added

- [agent] an AI agent records money moved between two accounts as one transfer, and corrects or cancels it
- the Windows installer speaks French and German, in the language of Windows
- the welcome and the problem report lead to the getting-started guide
- an update that failed can be reported by email, with what happened already written
- when a new version cannot update the portfolio, Folioneer goes back to the previous one by itself
- after going back to an older version, Folioneer offers to restore the copy that version left
- an alpha build says so, and a problem is reported by email in one click
- the whole portfolio can be saved to a file, and restored from it or from a copy kept here
- [update] the portfolio is copied at each new version, the two versions before are kept

### Fixed

- on Linux, the daily price download starts from a folder whose name has a space
- an account's country written with a space around it is refused, as the portfolio's is
- under FIFO, the results of a purchase sold in several parts add up exactly to its cost
- a correction gives the same figures as reopening the account, for operations of the same moment
- a trade in another currency always asks for its rate; the edit window no longer offers to move it
- a problem report leaves only with the lines its dialog shows
- a holding emptied by a fee in units keeps its average price
- a price edit that is refused says why, and so does an invalid price or date
- a badly written date is refused, and a failed split answer no longer reads as no split
- [performance] a cash transfer between accounts is no flow and no gain of an account's cash
- [holding] the lots of a holding read from the oldest to the newest, one carried in included
- the demo shows only the demo: unpriced assets wait, and an AI agent that connects is answered
- [account] editing an account shows its own cost method and profile, and loses none of it
- [account] the account forms follow the portfolio's country as soon as it changes
- in the demo, the age of prices and the current year count from the demo's date
- [update] a downloaded update installs even when a newer version was published since

## [0.28.0] - 2026-12-12

### Added

- [sync] sync between computers is removed; a portfolio you had synced keeps all its data here
- account and asset pickers list their entries by name, accents and case ignored

### Fixed

- the bundled SQLite and the JSON parser carry their latest security fixes

## [0.27.0] - 2026-12-06

### Added

- a first steps entry in the menu leads a new portfolio from its first account to its prices
- a welcome at first launch offers the demo or three settings, the portfolio's country among them
- explore an invented French portfolio, read-only, from Settings before entering your own

## [0.26.0] - 2026-12-05

### Added

- [transfer] cash is transferred to another account from the Cash row, as a movement inside the portfolio
- [transaction] a fraction sold for cash is recorded on its own from its holding and joins its operation

### Fixed

- the profile menu answers the arrow keys, Home and End
- [cash] a day's deposits, dividends and sales fund its purchases and withdrawals, in any order of entry

## [0.25.0] - 2026-11-30

### Added

- [agent] an agent records the fraction sold with a split or free shares, or on its own
- [agent] an agent records a spin-off and the fraction sold with a share exchange
- [transaction] a share exchange is recorded with the fraction sold for cash
- [transaction] free shares and a split are recorded with the fraction sold for cash
- [transaction] a fraction sold for cash shows in the journal, its operation deleted whole or line by line
- [transaction] a split, free shares or an exchange is recorded with the fraction sold for cash
- [transaction] a fraction of a share sold for cash is recorded, corrected and removed with its operation
- [transaction] a spin-off is recorded from the holding's row, its shares kept and part of its cost moved
- [transaction] a double-click on a journal line opens its correction
- [transaction] a merger is corrected and removed from the journal, each of its lines naming the other asset
- [transaction] a merger or an acquisition is recorded from the holding's row, its cost going to the shares received

## [0.24.0] - 2026-11-29

### Added

- [agent] an AI agent records a merger or an acquisition, the cost moving to the shares received

### Fixed

- [account] deleting an account removes it and everything it holds at once, or nothing
- [price] a fetched price or rate past a trillion is skipped, and a figure computed past it refused
- [sync] a change from another computer left waiting since an earlier update is applied at the next sync
- [sync] saving a change while a sync applies another computer's changes no longer fails either side

## [0.23.0] - 2026-11-28

### Added

- [agent] an AI agent reads an account's or the portfolio's performance by period
- [agent] an AI agent reads a currency rate, lists a pair's rates and records one, marked as its own

### Fixed

- [sync] sync no longer reports a price, a setting or a catch-up position as a conflict
- [agent] an AI agent reads whether an account takes management fees and whether an asset bears interest
- rates are grouped by thousands, a refused cancellation says why, an archived holding keeps its note
- an unreadable list of accounts or assets offers Retry, and a refused delete or archive says why

## [0.22.0] - 2026-11-23

### Added

- [agent] an agent creates an account with its management fees on, and an asset that bears interest

### Fixed

- [fee] a fee schedule no longer stops for good on a period already charged

## [0.21.2] - 2026-11-22

### Fixed

- [import] a refused mapper file says in the window's language what is wrong and on which line
- [price] a scheduled download flags an asset the provider has stopped quoting for a week
- [account] an account's currency can no longer be changed after it is created
- [sync] a change made on another computer no longer waits forever when it follows one this computer ignored
- [sync] a change recorded while a sync is applying now reaches the other computers

## [0.21.1] - 2026-11-22

### Fixed

- [price] a weekend download no longer counts assets as skipped, and rates download even when prices fail
- [account] the capital brought into an account counts a holding transferred in or out at its cost
- [price] a closing price the market had not finished at the daily download is recorded by the next one
- [sync] a sync that holds a change back or raises a notice now shows on the sync indicator at once
- [transaction] Back returns to the account chosen on the transaction list, and a refused deletion says why
- [sync] the sync page shows a finished sync without being reopened
- [account] an account viewed at a past date shows its cash line even when it held no cash

## [0.21.0] - 2026-11-21

### Added

- the startup screen shows the Folioneer brand over a faint watermark of its name
- [account] an account's header shows only its Global Value, so it fits on one line with its actions

### Fixed

- [sync): after a computer leaves sync, a new computer can join, and the others still get its last changes
  An area without a manifest — a device that left, or one whose manifest has not arrived — is
  replayed by a join and read by every sync (SYN-036A] its changes from 1 without a gap, each
- [update] a manual update check that fails now says so, and a version you dismissed shows again when found
- [update] a migration that fails while the window loads now shows its error screen instead of loading forever
- [update] when installing an update fails, Restart now stops spinning and the banner shows the error
- [holding] a holding row's action buttons show their name on hover and on focus, and none is cut off
- [dividend] a dividend in the account's currency takes a rate of 1, never one left over from another asset
- [dividend] a dividend too small to count in the account's currency, or too large, is refused with the reason
- [agent] an AI agent cannot merge entries into a transfer that puts a dividend before the asset was held

## [0.20.0] - 2026-11-15

### Added

- [agent] an AI agent reads the rules behind a holding's figures, each with a worked example, and no tax
- [agent] an AI agent reads each account's cost basis method and a holding's lots
- [account] a transfer under FIFO carries its lots, each with the date and cost it was acquired at
- [account] the account table no longer offers a Group by choice
- [import] a built-in preset reads Scalable Capital's transactions export
- [import] built-in presets read Interactive Brokers' Flex Query trades and cash transactions
- [import] an import mapper can read a deposit or a withdrawal from the sign of its amount

### Fixed

- [performance] a holding with no recorded price is worth what it cost, not zero
- [import] a transaction whose note spans several lines is no longer lost on import
- [split] a bonus issue recorded as free shares no longer shows as an unrecorded split
- [dividend] a dividend paid after its asset was sold is recorded on the day it was paid
- two accounts, profiles or categories cannot share a name that differs only by an accented capital
- the data export carries each account's holder

## [0.19.0] - 2026-11-09

### Added

- [agent] an AI agent works in the profile in use when it is allowed, and never reaches another
- [account] an account names its holder, shown and filtered in the list, never counted
- [account] an overview lists every profile with its value and performance, and no total
- [account] the window works inside one profile, switched from the header
- [account] figures and account lists read the profile in use, and an import stays within it
- [account] each device works in one profile, and a new account goes into it
- [account] accounts belong to profiles that sync across devices, and a transfer stays within one
- the data export carries the lots each sale took and the currency rates
- [account] the account form chooses the cost basis method and a holding shows its lots
- every account, asset, transaction and price exports as CSV or JSON, from Settings
- [account] an account in Germany, Spain or Poland realizes its gains first in, first out
- the window speaks German

### Fixed

- [sync] two profiles given one name on two devices at once are reported as a clash
- an amount above a trillion is refused when recorded, so every device can read it
- [price): on Windows the daily price download catches up a missed run and runs on battery
  The task is registered from its XML definition (`schtasks /Create /XML`] a
- [dividend] a dividend counts what was held on its date, so one on a share sold since records
- [performance] free shares and interest count as a gain in the yearly table, not as money in
- [performance] a holding's period it was not held at the start of shows a dash, as account details do
- a dialog's title reads clearly in dark mode, its dividers no brighter than the rest

## [0.18.0] - 2026-11-02

### Added

- a quantity carries eight decimals in the window, for an AI agent and on the command line
- [agent] an AI agent and the command line's JSON read every figure as decimal text
- [agent] an AI agent corrects and cancels what any agent session recorded, your entries stay yours

## [0.17.0] - 2026-11-01

### Added

- [price] choose a price source for this computer, Yahoo Finance once you accept its notice
- [sync] Sync's settings now live in the Settings dialog, in its Sync section
- [settings] Settings opens as a dialog over your screen, its settings in named sections
- [import] the import preview lists every row, and you record only what you confirm
- [import] an account's Import window reads your broker's CSV and saves how to read it as a mapper
- [import] an import mapper is a JSON file, added from a file and chosen again for its folder

### Fixed

- [import] a day's own deposit funds its purchases, so an import no longer counts the cash twice

## [0.16.0] - 2026-10-26

### Added

- [import): a confirmed import records its rows at once, adding the deposits its purchases need
  confirm_import (IMP-050 to IMP-053] the ready rows in date order in one write and one event;
- [import): a broker's file is previewed row by row, each matched to its asset and checked as if typed
  read_import_file and preview_import (IMP-010 to IMP-038] rows matched to assets, judged in
- [import] a broker's export is read whatever its encoding, separator, decimal mark and date format
- [agent): an AI agent reads an asset's price history over a period, with each price's source
  list_prices (AGT-075] an asset's prices between two dates, oldest first, 100 to a page,
- [import] a column mapping is saved under a name and is the same on each of your computers
- [update] a failed update puts your portfolio back as it was before, and says so
- [update] What's new shows which part of Folioneer each change is about
- [agent] the app says "AI agent" where it said agent, in English and French

## [0.15.0] - 2026-10-25

### Added

- the owner answers an agent's ask to replace four with a transfer
- an agent asks to replace four typed transactions with a transfer
- the journals read a transfer as one, edited and deleted whole
- transfer a holding to another account from its row
- a transfer is read as one, with its rate and its other account
- an agent records a transfer between two accounts
- a transfer moves a holding between accounts at its cost
- an agent creates the account a statement names
- every account offers the month view, and has no update frequency
- an agent corrects any transaction it recorded, as the window does

### Fixed

- the shipped crates carry no known vulnerability
- an agent's removal never takes a whole transfer for one line
- a split is read even for an asset served no new close
- a write-off without a reason is never given one when corrected
- an agent's note is shown as written, its other text bounded
- a refused sale or write-off names what was held on its date

## [0.14.0] - 2026-10-20

### Added

- an agent records interest and a management fee
- record and correct a write-off from the holding's row
- an agent records a write-off with its reason
- a write-off takes a quantity out of a holding at its cost

### Fixed

- a holding says when Yahoo reports a split it has not recorded
- an agent reads the splits Yahoo reports that an account lacks
- prices filled from Yahoo are no longer divided by later splits

## [0.13.0] - 2026-10-18

### Added

- choose the currency your whole portfolio is reported in
- choose an account's wrapper, and group the accounts by it
- each account carries its tax wrapper
- a price not updated says why
- an outdated price stands out, and each account counts them
- an outdated price is judged per asset class
- an asset whose price you type by hand says so, not "locked"

### Fixed

- a device joining a shared portfolio takes its reference currency
- a refused wrapper says it is not in the wrapper lists
- an account in another currency counts in the portfolio total
- no return figure for a window a holding was not held through
- an agent records quantities below 0.00001 as sent

## [0.12.0] - 2026-10-17

### Added

- agents preview cash, dividends, free shares, prices, corrections
- an agent previews a purchase, a sale, an opening balance, a split
- moving the portfolio to an empty folder asks to confirm first
- an agent asks before changing a transaction you typed

### Fixed

- an agent's preview shows the right cash on every account
- the updater no longer carries an unpacking library with known flaws
- a cloud conflict copy of the sync header no longer pauses sync
- the session dialog says its removal takes your corrections too

## [0.11.0] - 2026-10-16

### Added

- Claude Desktop connects to Folioneer from one file in the release
- the window says what an agent records, whatever view is open
- the window asks you before an agent removes what you typed
- an agent asks to remove a transaction you typed, one at a time

### Fixed

- the network layer takes rustls 0.23.46, past four advisories
- a computer never joins another's moved sync folder as its own
- a call an agent gave up on withdraws what it asked the window
- an agent's tools do what their rules say, with a test each
- what an agent adds or records shows in the window at once

## [0.10.0] - 2026-10-12

### Added

- an agent reads an asset's price at a past date
- an agent lists an account's transactions
- an agent adds an asset the portfolio does not have
- an agent client knows a read from a recording
- an agent records a split and free shares

### Fixed

- a computer joins a folder after starting over or a move

## [0.9.0] - 2026-10-11

### Added

- an agent records the price of an asset at a date, shown as "Agent"
- an agent or a command records a deposit, a withdrawal, a dividend

## [0.8.0] - 2026-10-10

### Added

- what a connected agent did, and one action to remove it
- an agent corrects or cancels what its own session recorded
- a computer that left sync can start over from the join refusal
- agents connect to the open application on Windows

### Fixed

- a computer that only declared a currency pair can join
- a fee schedule at exactly 100 % a year is refused
- a paused fee schedule is not charged for its pause
- cancelling around a management fee is refused with its reason

## [0.7.1] - 2026-10-10

### Fixed

- starting sync over from the sync page can be completed
- the date field cancels its delayed close when it disappears

## [0.7.0] - 2026-10-10

### Added

- an agent can record purchases and sales, marked as its own
- an agent can read the portfolio through the open application
- the command line adds an asset of each kind and finds it by ISIN
- a new asset starts with its kind: listed, crypto or custom
- an asset created twice by mistake is refused

### Fixed

- a recording an agent started completes even if you disconnect
- a date an agent sends as a number is refused, not read as today
- the full-page purchase form no longer offers cash as an asset
- an archived asset can no longer be sold by a command or an agent
- a purchase on an archived asset no longer promises to unarchive
- just after midnight, a date of today is no longer refused
- joining a folder from a newer version says to update the app

## [0.6.0] - 2026-10-05

### Added

- numbers are typed and shown with the comma in French

### Fixed

- correcting a transaction keeps the figures you did not touch
- the fetch progress counts an asset whose price could not be saved
- editing a dividend shows what a dividend has
- the performance page keeps the year you chose when it refreshes

## [0.5.0] - 2026-10-03

### Added

- sync has its own page, with its health and grouped actions
- a transaction form says why it cannot be saved
- add an asset from the command line
- list accounts and assets from the command line
- the command line's help is easy to read

### Fixed

- a deposit or withdrawal can be corrected after cash was withdrawn
- the core refuses a purchase or a sale of cash

## [0.4.0] - 2026-09-29

### Added

- explain why lifetime performance shows a dash
- record holdings from PowerShell and WSL on Windows
- record holdings, buys and sells from the command line on Linux

### Fixed

- switching accounts or assets fast never shows the one left behind
- the journal's cash balance counts interest on the cash line

## [0.3.0] - 2026-09-27

### Added

- prices are entered by hand; the app no longer fetches them

### Fixed

- the sync date shows the last sync that succeeded
- lists stay in place while they refresh after a change
- the daily price download runs when the app is an AppImage

## [0.2.0] - 2026-09-27

### Added

- exchange rates update by themselves at every launch

### Fixed

- the Settings page scrolls when it is taller than the window

## [0.1.0] - 2026-09-20

### Added

- track your investment portfolio privately, on your own computers
