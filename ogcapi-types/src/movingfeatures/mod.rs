pub mod temporal_complex_geometry;
pub mod temporal_geometry;
pub mod temporal_primitive_geometry;

pub mod mfjson_temporal_properties;
pub mod temporal_properties;
pub mod temporal_property;

pub mod crs;
pub mod trs;

/// A feature's `time`: the life span of a moving feature (MF-JSON, 7.2.3),
/// intervals of instants, or what another standard says under the name,
/// JSON-FG's object, as it is.
#[derive(serde::Deserialize, serde::Serialize, Debug, Clone, PartialEq)]
#[serde(untagged)]
pub enum Time {
    LifeSpan(
        #[serde(serialize_with = "crate::common::serialize_interval")]
        Vec<[Option<chrono::DateTime<chrono::Utc>>; 2]>,
    ),
    Other(serde_json::Value),
}

/// Whether `value` is its type's default, which a document leaves out.
pub(crate) fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}
