use serde_json::json;

use super::ToolDefinition;

/// AGT-065D — the tool that records a Fraction on its own.
pub(super) fn record_fraction() -> ToolDefinition {
    ToolDefinition {
        name: "record_fraction",
        title: "Record a fraction sold for cash",
        only_reads: false,
        description: "Record a fraction of a share of an asset held in an account, sold for cash by the broker after a split, free shares or an exchange: the fraction leaves at its cost, the cash is credited in the account's currency and the rest is realized. Give the operation it came from: operation_id, the id of that split's, free shares' or share exchange's received line as list_transactions shows it, or operation_group_id, its group — not both; record it with record_split, record_free_shares or record_share_exchange (fraction) when recording the operation itself. The recording follows the application's rules and is marked as recorded by this agent.",
        input_schema: json!({
            "type": "object",
            "properties": {
                "account": { "type": "string", "description": "The account's name, as list_accounts gives it." },
                "asset": { "type": "string", "description": "The asset's name, reference or ISIN, or REFERENCE@EXCHANGE when a reference is shared." },
                "quantity": { "type": ["string", "number"], "description": "The fraction sold, below one share." },
                "cash": { "type": ["string", "number"], "description": "The cash credited for it, in the account's currency." },
                "date": { "type": "string", "description": "The day it was paid, YYYY-MM-DD, today or earlier. Default: today." },
                "operation_group_id": { "type": "string", "description": "The operation it joins, as list_transactions gives it. Default: none." },
                "operation_id": { "type": "string", "description": "The operation it belongs to: the id of a split's, free shares' or share exchange's received line, as list_transactions gives it, instead of operation_group_id. Default: none." },
                "note": { "type": "string", "description": "A note kept with the transaction." }
            },
            "required": ["account", "asset", "quantity", "cash"],
            "additionalProperties": false
        }),
    }
}
