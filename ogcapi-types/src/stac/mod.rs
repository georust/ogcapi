mod asset;
mod catalog;
mod entity;
mod provider;
mod search;

pub use asset::Asset;
pub use catalog::Catalog;
pub use entity::StacEntity;
pub use provider::{Provider, ProviderRole};
pub use search::{SearchBody, SearchParams};

#[doc(inline)]
pub use crate::common::Collection;

#[doc(inline)]
pub use crate::features::Feature as Item;

/// The STAC version of what is written here.
pub const STAC_VERSION: &str = "1.0.0";

pub(crate) fn stac_version() -> String {
    STAC_VERSION.to_owned()
}

pub(crate) fn catalog() -> String {
    "Catalog".to_string()
}
