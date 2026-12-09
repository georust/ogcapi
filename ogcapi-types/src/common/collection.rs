use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::{Crs, Extent, Link};

// const CRS_REF: &str = "#/crs";

/// A body of resources that belong or are used together. An aggregate, set, or group of related resources.
#[derive(Serialize, Deserialize, Debug, PartialEq, Clone)]
#[cfg_attr(feature = "utoipa", derive(utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct Collection {
    pub id: String,
    /// `Collection` for a STAC collection; `Catalog` for a catalog kept among
    /// the collections, which is none.
    #[cfg(feature = "stac")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r#type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Keywords about the elements in the collection.
    ///
    /// Defined by OGC API - Records, STAC, and EDR — but not by OGC API - Features
    /// Part 1, where servers may use the member name for differently-shaped extensions
    /// (PDOK, for example, returns an array of objects). Gated so builds without these
    /// standards don't fail deserializing such documents; the raw value then lands in
    /// `additional_properties` instead.
    #[cfg(any(feature = "records", feature = "stac", feature = "edr"))]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keywords: Vec<String>,
    /// Attribution for the collection.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attribution: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extent: Option<Extent>,
    /// An indicator about the type of the items in the collection.
    #[serde(default = "feature")]
    pub item_type: String,
    /// The list of coordinate reference systems supported by the API; the first item is the default coordinate reference system.
    #[serde(default)]
    #[cfg_attr(feature = "utoipa", schema(value_type = Vec<String>))]
    pub crs: Vec<Crs>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "utoipa", schema(value_type = String))]
    pub storage_crs: Option<Crs>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub storage_crs_coordinate_epoch: Option<f32>,
    #[serde(default)]
    pub links: Vec<Link>,
    /// Detailed information relevant to individual query types
    #[cfg(feature = "edr")]
    #[serde(rename = "data_queries", skip_serializing_if = "Option::is_none")]
    pub data_queries: Option<crate::edr::DataQueries>,
    /// List of formats the results can be presented in
    #[cfg(feature = "edr")]
    #[serde(
        default,
        rename = "output_formats",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub output_formats: Vec<String>,
    /// List of the data parameters available in the collection
    #[cfg(feature = "edr")]
    #[serde(
        default,
        rename = "parameter_names",
        skip_serializing_if = "std::collections::HashMap::is_empty"
    )]
    pub parameter_names: std::collections::HashMap<String, crate::edr::ParameterNames>,
    /// The STAC version the Collection implements: a collection that has it
    /// is a STAC collection.
    #[cfg(feature = "stac")]
    #[serde(
        default,
        rename = "stac_version",
        skip_serializing_if = "Option::is_none"
    )]
    pub stac_version: Option<String>,
    // /// A list of extension identifiers the Collection implements.
    #[cfg(feature = "stac")]
    #[serde(
        default,
        rename = "stac_extensions",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub stac_extensions: Vec<String>,
    /// Collection's license(s), either a SPDX License identifier, `various` if
    /// multiple licenses apply or `proprietary` for all other cases.
    #[cfg(feature = "stac")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    /// A list of providers, which may include all organizations capturing or processing the data or the hosting provider.
    #[cfg(feature = "stac")]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub providers: Vec<crate::stac::Provider>,
    /// A map of property summaries, either a set of values, a range of values or a JSON Schema.
    #[cfg(feature = "stac")]
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub summaries: Map<String, Value>,
    /// Dictionary of asset objects that can be downloaded, each with a unique key.
    #[cfg(feature = "stac")]
    #[serde(default, skip_serializing_if = "std::collections::HashMap::is_empty")]
    pub assets: std::collections::HashMap<String, crate::stac::Asset>,
    #[cfg(feature = "movingfeatures")]
    #[serde(
        default,
        rename = "updateFrequency",
        skip_serializing_if = "Option::is_none"
    )]
    /// A time interval of sampling location. The time unit of this property is millisecond.
    pub update_frequency: Option<i64>,
    #[serde(flatten, default, skip_serializing_if = "Map::is_empty")]
    pub additional_properties: Map<String, Value>,
}

fn feature() -> String {
    "feature".to_string()
}

impl Collection {
    /// Makes the collection a STAC collection, where it isn't one: its type,
    /// the STAC version it implements, and a license, `proprietary`, which
    /// says no more than that it has one.
    #[cfg(feature = "stac")]
    pub fn stac(&mut self) {
        self.r#type.get_or_insert_with(|| "Collection".to_owned());
        self.stac_version
            .get_or_insert_with(crate::stac::stac_version);
        self.license.get_or_insert_with(|| "proprietary".to_owned());
    }
}

impl Collection {
    /// A collection of `id`, of features, in CRS84, with nothing else set.
    #[must_use]
    pub fn new(id: impl Into<String>) -> Self {
        Self {
            #[cfg(feature = "stac")]
            r#type: None,
            id: id.into(),
            title: Default::default(),
            description: Default::default(),
            #[cfg(any(feature = "records", feature = "stac", feature = "edr"))]
            keywords: Default::default(),
            attribution: Default::default(),
            extent: Default::default(),
            item_type: feature(),
            crs: vec![Crs::default2d()],
            storage_crs: Default::default(),
            storage_crs_coordinate_epoch: Default::default(),
            links: Default::default(),
            #[cfg(feature = "edr")]
            data_queries: Default::default(),
            #[cfg(feature = "edr")]
            output_formats: Default::default(),
            #[cfg(feature = "edr")]
            parameter_names: Default::default(),
            #[cfg(feature = "stac")]
            stac_version: None,
            #[cfg(feature = "stac")]
            stac_extensions: Default::default(),
            #[cfg(feature = "stac")]
            license: None,
            #[cfg(feature = "stac")]
            providers: Default::default(),
            #[cfg(feature = "stac")]
            summaries: Default::default(),
            #[cfg(feature = "stac")]
            assets: Default::default(),
            #[cfg(feature = "movingfeatures")]
            update_frequency: Default::default(),
            additional_properties: Default::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Collection;

    /// `keywords` is not part of OGC API - Features Part 1, so Features-only builds must
    /// not fail on servers that use the member name for other shapes — PDOK returns an
    /// array of objects. The value stays available in `additional_properties`.
    #[cfg(not(any(feature = "records", feature = "stac", feature = "edr")))]
    #[test]
    fn tolerates_non_record_keywords() {
        let collection: Collection = serde_json::from_str(
            r#"{
                "id": "pand",
                "keywords": [{"keyword": "pand"}, {"keyword": "BAG"}],
                "extent": {"spatial": {"bbox": [[-1.6, 48.0, 12.4, 56.1]]}}
            }"#,
        )
        .unwrap();
        assert!(collection.extent.is_some());
        assert!(collection.additional_properties.contains_key("keywords"));
    }

    #[cfg(any(feature = "records", feature = "stac", feature = "edr"))]
    #[test]
    fn keywords_roundtrip() {
        let collection: Collection = serde_json::from_str(
            r#"{"id": "test", "keywords": ["a", "b"], "license": "proprietary"}"#,
        )
        .unwrap();
        assert_eq!(collection.keywords, vec!["a", "b"]);
        let json = serde_json::to_value(&collection).unwrap();
        assert_eq!(json["keywords"], serde_json::json!(["a", "b"]));
    }
}
