//! Pure comparison vectors only. Storage, switching and observation lifetimes
//! belong to the Hub and Clients, not this crate.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Selection {
    pub project_revision: String,
    pub target: String,
    pub preview_generation: u64,
    pub selection_revision: String,
    pub digest: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ObservationKey {
    pub selection: Selection,
    pub client: String,
    pub document: String,
    pub surface: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Loaded,
    Rendered,
    Unsupported,
    Failed,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Observation {
    pub key: ObservationKey,
    pub outcome: Outcome,
}

impl Observation {
    /// Compare within the same authenticated tenant, Space and live session.
    /// Elapsed time is measured by the receiver, independent of Client clocks.
    pub fn current(&self, expected: &ObservationKey, age_ms: u64, ttl_ms: u64) -> Option<Outcome> {
        (self.key == *expected && age_ms < ttl_ms).then_some(self.outcome)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_stale_or_cross_target_render_receipts() {
        let key = ObservationKey {
            selection: Selection {
                project_revision: "r1".into(),
                target: "card.1".into(),
                preview_generation: 2,
                selection_revision: "s1".into(),
                digest: "a".repeat(64),
            },
            client: "desktop".into(),
            document: "doc".into(),
            surface: "main".into(),
        };
        for outcome in [
            Outcome::Loaded,
            Outcome::Unsupported,
            Outcome::Failed,
            Outcome::Rendered,
        ] {
            let obs = Observation {
                key: key.clone(),
                outcome,
            };
            assert_eq!(obs.current(&key, 99, 100), Some(outcome));
            assert_eq!(obs.current(&key, 100, 100), None);
            let mut others = vec![key.clone(); 8];
            others[0].selection.preview_generation += 1;
            others[1].selection.selection_revision = "s2".into();
            others[2].selection.project_revision = "r2".into();
            others[3].selection.digest = "b".repeat(64);
            others[4].selection.target = "card.2".into();
            others[5].client = "tablet".into();
            others[6].document = "next".into();
            others[7].surface = "detail".into();
            for other in others {
                assert_eq!(obs.current(&other, 0, 100), None);
            }
        }
    }
}
