use serde_json::json;

use super::ToolDefinition;

/// AGT-040 — the tool that lists the accounts.
pub(super) fn list_accounts() -> ToolDefinition {
    ToolDefinition {
        name: "list_accounts",
        title: "List accounts",
        only_reads: true,
        description: "The accounts, by name, each with its currency, its country (two letters), the identifier of its tax wrapper, or null, its holder, or null, its cost basis method, management_fees: whether record_management_fee is taken on it, and archived: whether the owner put it aside — its history is kept and counted, and nothing is recorded in it until it is unarchived. An account is named by its name in the other tools.",
        input_schema: json!({ "type": "object", "properties": {}, "additionalProperties": false }),
    }
}

/// AGT-068 — the tool that creates an account.
pub(super) fn add_account() -> ToolDefinition {
    ToolDefinition {
        name: "add_account",
        title: "Create an account",
        only_reads: false,
        description: "Create an account the portfolio does not have yet — a brokerage account, a savings plan, a crypto wallet — so that it can be recorded in, as the window creates one: its cash line is created with it, and its management fees are off unless management_fees is true. Look for it with list_accounts first: a name another account has is refused, case ignored. It is usable at once by its name and takes one place of the session's limit.",
        input_schema: json!({
            "type": "object",
            "properties": {
                "name": { "type": "string", "description": "The account's name, as the owner will see it. At most 100 characters." },
                "currency": { "type": "string", "description": "The ISO code of its currency: EUR, USD." },
                "bank": { "type": "string", "description": "The bank or broker that holds it. Optional; at most 100 characters." },
                "country": { "type": "string", "description": "Its country, two upper-case letters (FR, DE), when it is not the portfolio's. Optional." },
                "wrapper": { "type": "string", "description": "The identifier of its tax wrapper (fr_pea, brokerage), as list_accounts gives them. Optional." },
                "management_fees": { "type": "boolean", "description": "true when the account charges management fees as a share of what it holds — a life insurance account — so that record_management_fee is taken. Default: false." }
            },
            "required": ["name", "currency"],
            "additionalProperties": false
        }),
    }
}

/// AGT-110 — the tool that asks the owner to archive an account.
pub(super) fn request_archive_account() -> ToolDefinition {
    archiving_definition(
        "request_archive_account",
        "Ask to archive an account",
        "Ask the owner to archive an account that holds no asset and no cash: it leaves their list of accounts, nothing more is recorded in it, and its history is kept and still counts. The owner is shown it in the window and answers it alone; the call waits for that answer. Answered archived, already_archived when it was so before anything was asked, or refused with ArchivingRefused, which gives nothing else. An account that still holds something is refused with AccountNotEmpty.",
    )
}

/// AGT-110 — the tool that asks the owner to unarchive an account.
pub(super) fn request_unarchive_account() -> ToolDefinition {
    archiving_definition(
        "request_unarchive_account",
        "Ask to unarchive an account",
        "Ask the owner to unarchive an account, so that it is in their list again and can be recorded in — to record a forgotten transaction in it, for instance. The owner is shown it in the window and answers it alone; the call waits for that answer. Answered unarchived, not_archived when it was not archived before anything was asked, or refused with ArchivingRefused, which gives nothing else.",
    )
}

/// A request to archive or to unarchive an account as an agent is told of it.
fn archiving_definition(
    name: &'static str,
    title: &'static str,
    description: &'static str,
) -> ToolDefinition {
    ToolDefinition {
        name,
        title,
        only_reads: false,
        description,
        input_schema: json!({
            "type": "object",
            "properties": {
                "account": { "type": "string", "description": "The account's name, as list_accounts gives it." }
            },
            "required": ["account"],
            "additionalProperties": false
        }),
    }
}
