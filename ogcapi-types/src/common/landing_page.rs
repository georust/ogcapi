use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

#[cfg(feature = "edr")]
use crate::edr::{Contact, Provider};

use super::Link;

/// The Landing page is the entry point of a OGC API.
///
/// The Landing page provides links to:
/// * the API definition (link relations `service-desc` and `service-doc`),
/// * the Conformance declaration (path `/conformance`, link relation `conformance`), and
/// * the Collections (path `/collections`, link relation `data`).
#[derive(Serialize, Deserialize, Debug, PartialEq, Eq, Clone)]
#[cfg_attr(feature = "utoipa", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct LandingPage {
    /// `Catalog`, where the landing page is the root catalog of a STAC API.
    #[cfg(feature = "stac")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r#type: Option<String>,
    /// The STAC version the Catalog implements, where it is one.
    #[cfg(feature = "stac")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stac_version: Option<String>,
    /// A list of extension identifiers the Catalog implements.
    #[cfg(feature = "stac")]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stac_extensions: Vec<String>,
    /// Identifier for the Catalog.
    #[cfg(feature = "stac")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The title of the API.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// A textual description of the API.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Attribution for the API.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribution: Option<String>,
    /// Links to the resources exposed through this API
    #[serde(default)]
    pub links: Vec<Link>,
    #[cfg(feature = "edr")]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keywords: Vec<String>,
    #[cfg(feature = "edr")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<Provider>,
    #[cfg(feature = "edr")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contact: Option<Contact>,
    #[cfg(feature = "stac")]
    #[serde(default, rename = "conformsTo", skip_serializing_if = "Vec::is_empty")]
    pub conforms_to: Vec<String>,
    #[serde(flatten, default, skip_serializing_if = "Map::is_empty")]
    pub additional_properties: Map<String, Value>,
}

#[allow(clippy::derivable_impls)]
impl Default for LandingPage {
    fn default() -> Self {
        Self {
            #[cfg(feature = "stac")]
            r#type: None,
            #[cfg(feature = "stac")]
            stac_version: None,
            #[cfg(feature = "stac")]
            stac_extensions: Default::default(),
            #[cfg(feature = "stac")]
            id: None,
            title: Default::default(),
            description: Default::default(),
            attribution: Default::default(),
            links: Default::default(),
            #[cfg(feature = "edr")]
            keywords: Default::default(),
            #[cfg(feature = "edr")]
            provider: Default::default(),
            #[cfg(feature = "edr")]
            contact: Default::default(),
            #[cfg(feature = "stac")]
            conforms_to: Default::default(),
            additional_properties: Default::default(),
        }
    }
}

impl LandingPage {
    pub fn new(name: impl ToString) -> Self {
        LandingPage::default().title(name)
    }

    #[cfg(feature = "stac")]
    #[must_use]
    #[allow(clippy::needless_pass_by_value, reason = "Ok in builder")]
    pub fn id(mut self, id: impl ToString) -> Self {
        self.id = Some(id.to_string());
        self
    }

    /// Makes the landing page the root catalog of a STAC API: its type, the
    /// STAC version it implements, and an id, its title's where it has none.
    #[cfg(feature = "stac")]
    pub fn catalog(&mut self) {
        self.r#type = Some(crate::stac::catalog());
        self.stac_version = Some(crate::stac::stac_version());
        if self.id.is_none() {
            self.id.clone_from(&self.title);
        }
    }

    #[must_use]
    #[allow(clippy::needless_pass_by_value, reason = "Ok in builder")]
    pub fn title(mut self, title: impl ToString) -> Self {
        self.title = Some(title.to_string());
        self
    }

    #[must_use]
    #[allow(clippy::needless_pass_by_value, reason = "Ok in builder")]
    pub fn description(mut self, description: impl ToString) -> Self {
        self.description = Some(description.to_string());
        self
    }

    #[must_use]
    #[allow(clippy::needless_pass_by_value, reason = "Ok in builder")]
    pub fn links(mut self, links: Vec<Link>) -> Self {
        self.links = links;
        self
    }

    #[cfg(feature = "stac")]
    #[must_use]
    #[allow(clippy::needless_pass_by_value, reason = "Ok in builder")]
    pub fn conforms_to(mut self, classes: &[impl ToString]) -> Self {
        self.conforms_to = classes.iter().map(ToString::to_string).collect();
        self
    }
}
