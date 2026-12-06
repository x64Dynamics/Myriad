use crate::codec::PositionEncoding;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProtocolSchema {
    pub version: String,
    pub protocol_version: i32,
    pub has_configuration_state: bool,
    pub supports_compression: bool,
    pub position_encoding: String,
    pub c2s: HashMap<String, i32>,
    pub s2c: HashMap<String, i32>,
}

impl ProtocolSchema {
    pub fn for_version(mc_version: &str) -> Self {
        let raw = match mc_version {
            v if v.starts_with("1.7") => include_str!("../schemas/1.7.10.json"),
            v if v.starts_with("1.12") => include_str!("../schemas/1.12.2.json"),
            v if v.starts_with("1.16") => include_str!("../schemas/1.16.5.json"),
            v if v.starts_with("1.21") || v.starts_with("26.") => {
                include_str!("../schemas/1.21.1.json")
            }
            _ => include_str!("../schemas/1.20.1.json"),
        };
        serde_json::from_str(raw).expect("embedded protocol schema JSON must be valid")
    }

    pub fn pos_encoding(&self) -> PositionEncoding {
        if self.position_encoding == "legacy_xz_y" {
            PositionEncoding::LegacyXzY
        } else {
            PositionEncoding::ModernXZY
        }
    }

    pub fn c2s_id(&self, name: &str) -> i32 {
        *self.c2s.get(name).unwrap_or(&-1)
    }

    pub fn s2c_id(&self, name: &str) -> i32 {
        *self.s2c.get(name).unwrap_or(&-1)
    }
}
