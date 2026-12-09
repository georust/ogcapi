mod data_queries;
mod observed_property;
mod parameter_names;
mod query;
mod units;

pub use data_queries::DataQueries;
pub use observed_property::ObservedPropertyCollection;
pub use parameter_names::ParameterNames;
pub use query::{Query, QueryType, Z};
pub use units::Units;

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Default, Debug, PartialEq, Eq, Clone)]
#[cfg_attr(feature = "utoipa", derive(utoipa::ToSchema))]
pub struct Provider {
    /// Name of organization providing the service
    pub name: Option<String>,
    /// Link to service providers website
    pub url: Option<String>,
}

#[derive(Serialize, Deserialize, Default, Debug, PartialEq, Eq, Clone)]
#[cfg_attr(feature = "utoipa", derive(utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub struct Contact {
    /// Email address of service provider
    pub email: Option<String>,
    /// Phone number of service provider
    pub phone: Option<String>,
    /// Fax number of service provider
    pub fax: Option<String>,
    /// Hours of service
    pub hours: Option<String>,
    /// Instructions on how to contact the service provider
    pub instructions: Option<String>,
    /// Address of service provider
    pub address: Option<String>,
    /// Postal code of service provider
    pub postal_code: Option<String>,
    /// City of service provider
    pub city: Option<String>,
    /// State or province of service provider
    pub stateorprovince: Option<String>,
    /// Country of service provider
    pub country: Option<String>,
}
