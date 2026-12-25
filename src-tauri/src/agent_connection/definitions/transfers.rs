use serde_json::json;

use super::ToolDefinition;

/// AGT-065A — the tool that records a transfer of an asset.
pub(super) fn record_transfer() -> ToolDefinition {
    ToolDefinition {
        name: "record_transfer",
        title: "Record a transfer",
        only_reads: false,
        description: "Record an asset moved from one account of the portfolio to another — shares moved between brokers, coins sent from an exchange to a wallet: the quantity leaves the sending account at its average cost and enters the receiving one at that cost, converted at the rate between the two accounts' currencies; no cash moves and no gain is realized. When less arrives than was sent, the difference is a fee in kind, written off in the sending account. The transfer's parts follow the application's rules and are marked as recorded by this agent; cancel_recording on any of them removes the whole transfer, and a part is not corrected: cancel it and record the transfer again.",
        input_schema: json!({
            "type": "object",
            "properties": {
                "from": { "type": "string", "description": "The sending account's name, as list_accounts gives it." },
                "to": { "type": "string", "description": "The receiving account's name, as list_accounts gives it." },
                "asset": { "type": "string", "description": "The asset's name, reference or ISIN, or REFERENCE@EXCHANGE when a reference is shared." },
                "quantity": { "type": ["string", "number"], "description": "How much of the asset left the sending account." },
                "received": { "type": ["string", "number"], "description": "How much reached the receiving account, not above quantity. Default: quantity." },
                "rate": { "type": ["string", "number"], "description": "Units of the receiving account's currency for one unit of the sending account's. Default: the rate stored for that date; give none between accounts of one currency." },
                "date": { "type": "string", "description": "YYYY-MM-DD, today or earlier. Default: today." },
                "note": { "type": "string", "description": "A note kept with each part of the transfer." }
            },
            "required": ["from", "to", "asset", "quantity"],
            "additionalProperties": false
        }),
    }
}

/// AGT-065E — the tool that records a cash transfer.
pub(super) fn record_cash_transfer() -> ToolDefinition {
    ToolDefinition {
        name: "record_cash_transfer",
        title: "Record a cash transfer",
        only_reads: false,
        description: "Record cash moved from one account of the portfolio to another: the amount leaves the sending account's cash and reaches the receiving one's, converted at the rate between their currencies. It is no money brought into the portfolio or taken out of it: record it rather than a withdrawal and a deposit. A bank's fee is an Account Fee of its own: record it with record_account_fee, in the account it was taken from. When less arrives than was sent, give as amount what arrived, in the sending account's currency, and record what is missing as an Account Fee of the sending account. Its two sides are marked as recorded by this agent; correct_recording and cancel_recording on either change or remove both.",
        input_schema: json!({
            "type": "object",
            "properties": {
                "from": { "type": "string", "description": "The sending account's name, as list_accounts gives it." },
                "to": { "type": "string", "description": "The receiving account's name, as list_accounts gives it." },
                "amount": { "type": ["string", "number"], "description": "The amount sent, in the sending account's currency." },
                "rate": { "type": ["string", "number"], "description": "Units of the receiving account's currency for one unit of the sending account's. Default: the rate stored for that date; give none between accounts of one currency." },
                "date": { "type": "string", "description": "YYYY-MM-DD, today or earlier. Default: today." },
                "note": { "type": "string", "description": "A note kept with both sides of the transfer." }
            },
            "required": ["from", "to", "amount"],
            "additionalProperties": false
        }),
    }
}
