use serde_json::json;

use super::ToolDefinition;

/// AGT-065I — the tool that records a return of capital.
pub(super) fn record_return_of_capital() -> ToolDefinition {
    ToolDefinition {
        name: "record_return_of_capital",
        title: "Record a return of capital",
        only_reads: false,
        description: "Record capital an asset paid back to an account that holds it, or held it: the cash of the account receives it and the holding's cost falls by as much, never below 0 — lot by lot under FIFO — and what goes beyond the cost is realized, as a sale's result is; the quantity held does not change. It is no dividend and no income: a dividend paid in cash is recorded with record_dividend, a dividend paid in shares with record_free_shares. A preview shows the holding's average price before and after, not the cost lowered nor what goes beyond it: read those with list_transactions once it is recorded. The recording follows the application's rules and is marked as recorded by this agent.",
        input_schema: json!({
            "type": "object",
            "properties": {
                "account": { "type": "string", "description": "The account's name, as list_accounts gives it." },
                "asset": { "type": "string", "description": "The name, reference or ISIN of the asset that paid it back, or REFERENCE@EXCHANGE when a reference is shared." },
                "amount": { "type": ["string", "number"], "description": "The total received, in the asset's currency." },
                "rate": { "type": ["string", "number"], "description": "Exchange rate from the asset's currency to the account's, needed when they differ; 1 when the amount is already in the account's currency." },
                "date": { "type": "string", "description": "YYYY-MM-DD, today or earlier. Default: today." },
                "note": { "type": "string", "description": "A note kept with the transaction." }
            },
            "required": ["account", "asset", "amount"],
            "additionalProperties": false
        }),
    }
}
