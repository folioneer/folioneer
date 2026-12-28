//! The agent connection (AGT spec, TODO-051): an interface beside the window, like the command
//! line. An agent client starts the program with `--mcp`; that bridge holds no data and
//! passes each tool call to the running application over a local channel (ADR-023). The
//! application asks its owner before serving a connection, and runs every tool through the
//! queries the window uses.

// On a system without a channel (AGT-023) the application's side of it compiles and is not
// called.
#![cfg_attr(not(any(unix, windows)), allow(dead_code))]

#[cfg(feature = "app")]
pub(crate) mod api;
pub(crate) mod bridge;
pub(crate) mod channel;
#[cfg(feature = "app")]
mod claude_desktop_file;
mod definitions;
pub(crate) mod gate;
mod mcp;
pub(crate) mod requests;
pub(crate) mod restore;
mod rules;
pub(crate) mod server;
pub(crate) mod sessions;
pub(crate) mod tools;
mod under_way;
mod wire;

#[cfg(all(test, any(unix, windows)))]
mod account_fee_tests;
#[cfg(all(test, any(unix, windows)))]
mod archived_account_tests;
#[cfg(all(test, any(unix, windows)))]
mod cash_replacement_tests;
#[cfg(all(test, any(unix, windows)))]
mod cash_transfer_tests;
#[cfg(all(test, any(unix, windows)))]
mod end_to_end_tests;
#[cfg(test)]
mod exchange_rate_tests;
#[cfg(all(test, any(unix, windows)))]
mod holding_note_tests;
#[cfg(all(test, any(unix, windows)))]
mod outdated_price_tests;
#[cfg(all(test, any(unix, windows)))]
mod removal_request_tests;
#[cfg(all(test, any(unix, windows)))]
mod return_of_capital_tests;
#[cfg(all(test, any(unix, windows)))]
mod session_end_tests;
