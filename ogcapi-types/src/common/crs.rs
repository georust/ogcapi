use std::{
    fmt,
    str::{self, FromStr},
};

use serde::{Deserialize, Serialize, de::Visitor};

/// Default CRS for coordinates without height
pub const OGC_CRS84: &str = "http://www.opengis.net/def/crs/OGC/1.3/CRS84";

/// Default CRS for coordinates with height
pub const OGC_CRS84H: &str = "http://www.opengis.net/def/crs/OGC/0/CRS84h";

/// Coordinate Reference System (CRS)
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Crs {
    pub authority: Authority,
    pub version: String,
    pub code: String,
}

impl Crs {
    #[allow(
        clippy::needless_pass_by_value,
        reason = "This is a constructor, so passing by value is fine."
    )]
    pub fn new(authority: Authority, version: impl ToString, code: impl ToString) -> Self {
        Crs {
            authority,
            version: version.to_string(),
            code: code.to_string(),
        }
    }

    #[must_use]
    pub fn default2d() -> Self {
        Self::new(Authority::OGC, "1.3", "CRS84")
    }

    #[must_use]
    pub fn default3d() -> Self {
        Self::new(Authority::OGC, "0".to_string(), "CRS84h".to_string())
    }

    #[must_use]
    pub fn from_epsg(code: i32) -> Self {
        Crs::new(Authority::EPSG, "0", code)
    }

    #[must_use]
    pub fn from_srid(code: i32) -> Self {
        if code == 4326 {
            Crs::default2d()
        } else {
            Crs::new(Authority::EPSG, "0", code)
        }
    }

    #[must_use]
    pub fn to_urn(&self) -> String {
        format!(
            "urn:ogc:def:crs:{authority}:{version}:{code}",
            authority = self.authority,
            version = self.version,
            code = self.code
        )
    }

    #[must_use]
    pub fn to_epsg(&self) -> Option<Crs> {
        match self.authority {
            Authority::OGC => match self.code.as_str() {
                "CRS84h" => Some(Crs::new(Authority::EPSG, "0", "4979")),
                _ => None,
            },
            Authority::EPSG => Some(self.to_owned()),
        }
    }

    #[must_use]
    pub fn as_epsg(&self) -> Option<i32> {
        match self.authority {
            Authority::OGC => match self.code.as_str() {
                "CRS84" => Some(4326),
                "CRS84h" => Some(4979),
                _ => {
                    log::error!("Unable to extract epsg code from `{self}`");
                    None
                }
            },
            Authority::EPSG => self.code.parse().ok(),
        }
    }

    #[must_use]
    pub fn as_srid(&self) -> Option<i32> {
        match self.authority {
            Authority::OGC => match self.code.as_str() {
                "CRS84" => Some(4326),
                "CRS84h" => Some(4979),
                _ => {
                    log::error!("Unable to extract srid code from `{self}`");
                    None
                }
            },
            Authority::EPSG => self.code.parse().ok(),
        }
    }

    /// "AUTHORITY:CODE", like "EPSG:25832"
    #[must_use]
    pub fn as_known_crs(&self) -> String {
        format!("{}:{}", self.authority, self.code)
    }
}

impl fmt::Display for Crs {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(
            f,
            "http://www.opengis.net/def/crs/{authority}/{version}/{code}",
            authority = self.authority,
            version = self.version,
            code = self.code
        )
    }
}

impl str::FromStr for Crs {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let parts: Vec<&str> = if s.starts_with("http") {
            s.trim_start_matches("http://www.opengis.net/def/crs/")
                .split('/')
                .collect()
        } else if s.starts_with("urn") {
            s.trim_start_matches("urn:ogc:def:crs:")
                .split(':')
                .collect()
        } else {
            s.split(':').collect()
        };
        match parts.len() {
            3 => Ok(Crs::new(
                Authority::from_str(parts[0])?,
                if parts[1].is_empty() { "0" } else { parts[1] },
                parts[2],
            )),
            2 => Ok(Crs::new(Authority::from_str(parts[0])?, "0", parts[1])),
            _ => Err(format!("Unable to parse CRS from `{s}`!")),
        }
    }
}

struct StrVisitior;

impl Visitor<'_> for StrVisitior {
    type Value = Crs;

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("a crs string")
    }

    fn visit_str<E>(self, v: &str) -> Result<Self::Value, E>
    where
        E: serde::de::Error,
    {
        match Crs::from_str(v) {
            Ok(crs) => Ok(crs),
            Err(e) => Err(E::custom(e)),
        }
    }
}

impl<'de> Deserialize<'de> for Crs {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        deserializer.deserialize_string(StrVisitior)
    }
}

impl Serialize for Crs {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}

/// CRS Authorities
#[derive(Serialize, Deserialize, Debug, PartialEq, Eq, PartialOrd, Ord, Clone, Hash)]
#[non_exhaustive]
pub enum Authority {
    OGC,
    EPSG,
}

impl fmt::Display for Authority {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Authority::OGC => write!(f, "OGC"),
            Authority::EPSG => write!(f, "EPSG"),
        }
    }
}

impl FromStr for Authority {
    type Err = &'static str;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "OGC" => Ok(Authority::OGC),
            "EPSG" => Ok(Authority::EPSG),
            _ => Err("Unknown crs authority!"),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use crate::common::{Crs, OGC_CRS84};

    #[test]
    fn parse_crs() {
        let crs = Crs::from_str(OGC_CRS84).unwrap();
        assert_eq!(format!("{crs:#}"), OGC_CRS84);
    }

    #[test]
    fn serde_crs() {
        let original = format!("\"{OGC_CRS84}\"");
        let crs: Crs = serde_json::from_str(&original).unwrap();
        let crs_str = serde_json::to_string(&crs).unwrap();
        assert_eq!(crs_str, original);
    }

    #[test]
    fn from_epsg() {
        let code = 4979;
        let crs = Crs::from_epsg(code);
        assert_eq!(
            crs.to_string(),
            "http://www.opengis.net/def/crs/EPSG/0/4979".to_string()
        );

        let epsg = crs.as_epsg();
        assert_eq!(epsg, Some(code));
    }

    #[test]
    fn into_epsg() {
        let crs = Crs::from_epsg(4979);
        assert_eq!(
            crs.to_string(),
            "http://www.opengis.net/def/crs/EPSG/0/4979".to_string()
        );
    }

    #[test]
    fn to_epsg() {
        let crs = Crs::from_str("http://www.opengis.net/def/crs/EPSG/0/4979").unwrap();
        assert_eq!(crs.to_epsg(), Some(Crs::from_epsg(4979)));
    }
}
