use serde_json::json;

use super::ToolDefinition;

/// AGT-044 — the tool that records an opening balance.
pub(super) fn record_opening_balance() -> ToolDefinition {
    ToolDefinition {
        name: "record_opening_balance",
        title: "Record an opening balance",
        only_reads: false,
        description: "Record what an account already held of an asset on a date: the quantity and its total cost. The recording follows the application's rules and is marked as recorded by this agent.",
        input_schema: json!({
            "type": "object",
            "properties": {
                "account": { "type": "string", "description": "The account's name, as list_accounts gives it." },
                "asset": { "type": "string", "description": "The asset's name, reference or ISIN, or REFERENCE@EXCHANGE when a reference is shared." },
                "quantity": { "type": ["string", "number"], "description": "How many units were held." },
                "total_cost": { "type": ["string", "number"], "description": "What they cost in all, in the account's currency." },
                "rate": { "type": ["string", "number"], "description": "Exchange rate from the asset's currency to the account's, needed when they differ. It values the holding and never changes its cost." },
                "date": { "type": "string", "description": "YYYY-MM-DD, today or earlier. Default: today." }
            },
            "required": ["account", "asset", "quantity", "total_cost"],
            "additionalProperties": false
        }),
    }
}

/// AGT-044 — the tool that records a purchase.
pub(super) fn record_purchase() -> ToolDefinition {
    trade_definition(
        "record_purchase",
        "Record a purchase",
        "Record a purchase of an asset in an account. Give either the unit price, in the asset's currency, or the broker's all-in total, in the account's currency. The cash of the account pays for it. The recording follows the application's rules and is marked as recorded by this agent.",
    )
}

/// AGT-044 — the tool that records a sale.
pub(super) fn record_sale() -> ToolDefinition {
    trade_definition(
        "record_sale",
        "Record a sale",
        "Record a sale of an asset held in an account. Give either the unit price, in the asset's currency, or the broker's all-in total, in the account's currency. The recording follows the application's rules and is marked as recorded by this agent.",
    )
}

/// A purchase or a sale as an agent is told of it.
fn trade_definition(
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
                "account": { "type": "string", "description": "The account's name, as list_accounts gives it." },
                "asset": { "type": "string", "description": "The asset's name, reference or ISIN, or REFERENCE@EXCHANGE when a reference is shared." },
                "quantity": { "type": ["string", "number"], "description": "How many units." },
                "price": { "type": ["string", "number"], "description": "Unit price, in the asset's currency. Not with total." },
                "total": { "type": ["string", "number"], "description": "The broker's all-in amount, in the account's currency. Not with price." },
                "fees": { "type": ["string", "number"], "description": "Fees, in the account's currency. Default: 0." },
                "rate": { "type": ["string", "number"], "description": "Exchange rate from the asset's currency to the account's, needed when they differ." },
                "date": { "type": "string", "description": "YYYY-MM-DD, today or earlier. Default: today." },
                "note": { "type": "string", "description": "A note kept with the transaction." }
            },
            "required": ["account", "asset", "quantity"],
            "additionalProperties": false
        }),
    }
}
