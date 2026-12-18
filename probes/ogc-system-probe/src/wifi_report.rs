//! Keep private addresses and network records out of the report.
extern crate alloc;
use alloc::{format, string::String};

pub fn text(bytes: &[u8]) -> String {
    bytes
        .iter()
        .take_while(|&&b| b != 0)
        .map(|&b| match b {
            b' '..=b'!' | b'#'..=b'[' | b']'..=b'~' => b as char,
            _ => '?',
        })
        .collect()
}

#[derive(Default)]
pub struct Report {
    pub ios: i32,
    pub revision: i32,
    pub info: Option<(String, String, u16, u16, u8, u8)>,
    pub stage: &'static str,
    pub code: i32,
    pub before: usize,
    pub after: usize,
}

impl Report {
    pub fn json(&self) -> String {
        let info = match &self.info {
            Some((version, country, channels, ds, channel, initialized)) => format!(
                r#"{{"version":"{version}","country":"{country}","channels":{channels},"ds_channels":{ds},"channel":{channel},"initialized":{initialized}}}"#
            ),
            None => String::from("null"),
        };
        format!(
            r#"{{"schema":1,"probe":"WIFI-01","ios":{},"revision":{},"driver":{},"stage":"{}","code":{},"arena_before":{},"arena_after":{},"chipset":null,"authentication_attempted":false,"wpa3_verified":false}}"#,
            self.ios, self.revision, info, self.stage, self.code, self.before, self.after
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_driver_fields_remain_valid_json() {
        let bytes: Vec<_> = (1..=255u8).collect();
        let r = Report {
            info: Some((text(&bytes), text(b"US\0x"), 1, 2, 3, 1)),
            stage: "Complete",
            ..Report::default()
        };
        let v: serde_json::Value = serde_json::from_str(&r.json()).unwrap();
        assert_eq!(v["driver"]["country"], "US");
        assert_eq!(v["driver"]["version"].as_str().unwrap().len(), 255);
        assert_eq!(v["wpa3_verified"], false);
    }
    #[test]
    fn failed_information_request_has_no_invented_identity() {
        let r = Report {
            stage: "Info",
            code: -6,
            ..Report::default()
        };
        let v: serde_json::Value = serde_json::from_str(&r.json()).unwrap();
        assert!(v["driver"].is_null() && v["chipset"].is_null());
        assert_eq!(v["code"], -6);
        assert_eq!(v["authentication_attempted"], false);
    }
}
