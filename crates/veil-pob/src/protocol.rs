//! JSON lines between the overlay and the worker, one message per line.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Request {
    pub id: u64,
    #[serde(flatten)]
    pub command: Command,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Command {
    /// The XML travels by value: Lua on Windows cannot open non-ANSI paths.
    Load {
        name: String,
        xml: String,
    },
    Compare {
        text: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Response {
    Ready { version: String },
    Fatal { message: String },
    Loaded { id: u64 },
    Comparison { id: u64, comparison: Comparison },
    Error { id: u64, message: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Unsupported {
    UnknownBase,
    FlaskOrCharm,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Comparison {
    pub item_name: String,
    /// Modifier lines PoB does not understand and therefore does not count.
    pub unparsed: Vec<String>,
    pub unsupported: Option<Unsupported>,
    pub level_required: Option<u32>,
    pub character_level: u32,
    pub no_main_skill: bool,
    /// Best slot first.
    pub slots: Vec<SlotResult>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SlotResult {
    pub slot: String,
    pub replaced: Option<String>,
    pub already_equipped: bool,
    pub stats: Vec<StatChange>,
    /// Which of `stats` is the damage number behind `damage_percent`.
    pub damage_key: Option<String>,
    pub damage_percent: Option<f64>,
    pub ehp_percent: Option<f64>,
    pub unmet: Vec<Unmet>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct StatChange {
    pub key: String,
    pub label: String,
    pub diff: f64,
    /// Relative change, for stats where PoB shows one.
    pub percent: Option<f64>,
    pub lower_is_better: bool,
    /// `diff` itself is in percent (resistances, movement speed).
    pub unit_percent: bool,
}

/// A requirement not met once the item is equipped: `Str`, `Dex`, `Int`,
/// `Omni` or `Level`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Unmet {
    pub what: String,
    pub required: f64,
    pub have: f64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_shape() {
        let request = Request {
            id: 7,
            command: Command::Compare {
                text: "a\nb".into(),
            },
        };
        let json = serde_json::to_string(&request).unwrap();
        assert_eq!(json, r#"{"id":7,"compare":{"text":"a\nb"}}"#);
        assert_eq!(serde_json::from_str::<Request>(&json).unwrap(), request);
    }

    #[test]
    fn response_round_trip() {
        let response = Response::Comparison {
            id: 3,
            comparison: Comparison {
                item_name: "x".into(),
                unsupported: Some(Unsupported::UnknownBase),
                ..Default::default()
            },
        };
        let json = serde_json::to_string(&response).unwrap();
        assert!(!json.contains('\n'));
        assert_eq!(serde_json::from_str::<Response>(&json).unwrap(), response);
    }
}
