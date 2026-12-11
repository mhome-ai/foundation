//! Business fact dependencies, independent of the six rendered prompt sections.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// One pending batch is bounded even when many connections change. Overflow is handled by
/// the host's sticky baseline-required flag, never by silently truncating this document.
pub const MAX_INBOX_DEPENDENCIES: usize = 128;

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum InboxDependency {
    SpaceMetadata,
    HomeLocation,
    SpacePreferences,
    SpaceMembers,
    UserProfile,
    AgentIdentity,
    AgentMemory,
    IntegrationCatalog,
    IntegrationMembership,
    IntegrationConnection(String),
}

impl InboxDependency {
    /// A full baseline also enumerates connection membership and materializes its capabilities.
    /// This is not a wildcard subscription or a request to add one marker per stored connection.
    pub const BASELINE: [Self; 9] = [
        Self::SpaceMetadata,
        Self::HomeLocation,
        Self::SpacePreferences,
        Self::SpaceMembers,
        Self::UserProfile,
        Self::AgentIdentity,
        Self::AgentMemory,
        Self::IntegrationCatalog,
        Self::IntegrationMembership,
    ];

    pub fn key(&self) -> String {
        match self {
            Self::SpaceMetadata => "space_metadata".into(),
            Self::HomeLocation => "home_location".into(),
            Self::SpacePreferences => "space_preferences".into(),
            Self::SpaceMembers => "space_members".into(),
            Self::UserProfile => "user_profile".into(),
            Self::AgentIdentity => "agent_identity".into(),
            Self::AgentMemory => "agent_memory".into(),
            Self::IntegrationCatalog => "integration_catalog".into(),
            Self::IntegrationMembership => "integration_membership".into(),
            Self::IntegrationConnection(id) => format!("integration_connection:{id}"),
        }
    }

    pub fn parse(value: &str) -> Result<Self, &'static str> {
        for dependency in Self::BASELINE {
            if dependency.key() == value {
                return Ok(dependency);
            }
        }
        if let Some(id) = value.strip_prefix("integration_connection:")
            && !id.is_empty()
            && id.len() <= 128
            && id
                .bytes()
                .all(|ch| ch.is_ascii_alphanumeric() || b"._:-".contains(&ch))
        {
            return Ok(Self::IntegrationConnection(id.into()));
        }
        Err("invalid Inbox fact dependency")
    }

    pub fn validate(&self) -> Result<(), &'static str> {
        Self::parse(&self.key()).map(|_| ())
    }
}

impl Serialize for InboxDependency {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.validate().map_err(serde::ser::Error::custom)?;
        serializer.serialize_str(&self.key())
    }
}

impl<'de> Deserialize<'de> for InboxDependency {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        Self::parse(&value).map_err(serde::de::Error::custom)
    }
}
