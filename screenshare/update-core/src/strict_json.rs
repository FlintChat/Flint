//! Reject ambiguous duplicate object members, including inside signed payloads.
use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::Value;
pub(crate) struct StrictJson(pub Value);
impl<'de> Deserialize<'de> for StrictJson {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct StrictVisitor;
        impl<'de> Visitor<'de> for StrictVisitor {
            type Value = StrictJson;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("unambiguous JSON")
            }
            fn visit_bool<E: de::Error>(self, v: bool) -> Result<Self::Value, E> {
                Ok(StrictJson(Value::Bool(v)))
            }
            fn visit_i64<E: de::Error>(self, v: i64) -> Result<Self::Value, E> {
                Ok(StrictJson(Value::from(v)))
            }
            fn visit_u64<E: de::Error>(self, v: u64) -> Result<Self::Value, E> {
                Ok(StrictJson(Value::from(v)))
            }
            fn visit_f64<E: de::Error>(self, _: f64) -> Result<Self::Value, E> {
                Err(E::custom("Manifest floating point numbers are forbidden"))
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
                Ok(StrictJson(Value::from(v)))
            }
            fn visit_string<E: de::Error>(self, v: String) -> Result<Self::Value, E> {
                Ok(StrictJson(Value::from(v)))
            }
            fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(StrictJson(Value::Null))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let mut values = Vec::new();
                while let Some(StrictJson(v)) = seq.next_element()? {
                    values.push(v);
                }
                Ok(StrictJson(Value::Array(values)))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut values = serde_json::Map::new();
                while let Some((key, StrictJson(value))) = map.next_entry::<String, StrictJson>()? {
                    if values.insert(key, value).is_some() {
                        return Err(de::Error::custom("Duplicate JSON member"));
                    }
                }
                Ok(StrictJson(Value::Object(values)))
            }
        }
        d.deserialize_any(StrictVisitor)
    }
}

#[cfg(test)]
mod tests {
    use super::StrictJson;

    #[test]
    fn rejects_duplicate_members_at_any_nesting_level() {
        for input in [
            r#"{"key":1,"key":2}"#,
            r#"{"outer":{"key":1,"key":2}}"#,
            r#"[{"key":1,"key":2}]"#,
        ] {
            assert!(serde_json::from_str::<StrictJson>(input).is_err());
        }
    }

    #[test]
    fn accepts_json_values_without_duplicate_members() {
        let parsed: StrictJson =
            serde_json::from_slice(br#"{"enabled":true,"count":3,"items":[null,"ok"]}"#).unwrap();
        assert_eq!(parsed.0["enabled"], true);
        assert_eq!(parsed.0["count"], 3);
        assert_eq!(parsed.0["items"][1], "ok");
    }

    #[test]
    fn rejects_floating_point_numbers_in_signed_payloads() {
        let error = serde_json::from_slice::<StrictJson>(br#"{"ratio":1.5}"#)
            .err()
            .expect("floating point payloads must be rejected");
        assert!(error.to_string().contains("floating point"));
    }
}
