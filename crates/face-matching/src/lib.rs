//! Pure matching used by Core; evidence producers do not choose matching policy.
use person_api::{GalleryEntry, MatchPolicy, PersonKind};
#[derive(Debug, Clone, PartialEq)]
pub enum Match {
    Identified {
        person_id: String,
        cluster_id: String,
        score: f32,
    },
    Invalid,
    Unmatched,
    Ambiguous,
}
pub fn validate_vector(vector: &[f32], dimensions: usize) -> bool {
    vector.len() == dimensions
        && dimensions > 0
        && vector.iter().all(|v| v.is_finite())
        && (vector.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() - 1.0).abs() < 0.01
}
pub fn cosine(a: &[f32], b: &[f32]) -> Option<f32> {
    if a.is_empty() || a.len() != b.len() || !a.iter().chain(b).all(|v| v.is_finite()) {
        return None;
    }
    let dot: f64 = a.iter().zip(b).map(|(x, y)| *x as f64 * *y as f64).sum();
    let norm = (a.iter().map(|x| (*x as f64).powi(2)).sum::<f64>()
        * b.iter().map(|x| (*x as f64).powi(2)).sum::<f64>())
    .sqrt();
    (norm > 1e-12).then(|| (dot / norm).clamp(-1.0, 1.0) as f32)
}
pub fn score(vector: &[f32], entry: &GalleryEntry) -> Option<f32> {
    let centroid = cosine(vector, &entry.centroid)?;
    let exemplar = entry.exemplars.iter().try_fold(None::<f32>, |best, e| {
        let similarity = cosine(vector, e)?;
        Some(Some(best.map_or(similarity, |v| v.max(similarity))))
    })?;
    Some(exemplar.map_or(centroid, |e| centroid * 0.6 + e * 0.4))
}
pub fn identify(vector: &[f32], entries: &[GalleryEntry], policy: &MatchPolicy) -> Match {
    if policy.validate().is_err() || !validate_vector(vector, vector.len()) {
        return Match::Invalid;
    }
    let Some(mut ranked) = entries
        .iter()
        .filter(|entry| entry.kind.is_physical())
        .map(|entry| score(vector, entry).map(|s| (entry, s)))
        .collect::<Option<Vec<_>>>()
    else {
        return Match::Invalid;
    };
    ranked.sort_by(|(a, x), (b, y)| y.total_cmp(x).then_with(|| a.cluster_id.cmp(&b.cluster_id)));
    let Some((best, value)) = ranked.iter().find(|(entry, value)| {
        *value
            >= if entry.kind == PersonKind::Known {
                policy.known_threshold
            } else {
                policy.unknown_threshold
            }
    }) else {
        return Match::Unmatched;
    };
    // Multiple pose clusters of the same named person are one identity, not competing people.
    if ranked.iter().any(|(other, s)| {
        let same_person = best.person_id == other.person_id;
        other.cluster_id != best.cluster_id && !same_person && *value - *s < policy.ambiguity_margin
    }) {
        return Match::Ambiguous;
    }
    Match::Identified {
        person_id: best.person_id.clone(),
        cluster_id: best.cluster_id.clone(),
        score: *value,
    }
}
/// Recognition uses every candidate for ambiguity checks, including provisional ones.
/// Provisional winners remain uncertain until enough independent evidence is retained.
pub fn recognize(vector: &[f32], entries: &[GalleryEntry], policy: &MatchPolicy) -> Match {
    let matched = identify(vector, entries, policy);
    let cluster = match &matched {
        Match::Identified { cluster_id, .. } => Some(cluster_id),
        _ => None,
    };
    if cluster.is_some_and(|id| {
        entries
            .iter()
            .any(|e| e.kind.is_physical() && &e.cluster_id == id && e.provisional)
    }) {
        Match::Ambiguous
    } else {
        matched
    }
}
pub fn centroid(vectors: &[Vec<f32>]) -> Option<Vec<f32>> {
    let dimensions = vectors.first()?.len();
    if vectors.iter().any(|v| !validate_vector(v, dimensions)) {
        return None;
    }
    let mut sum = vec![0.0f64; dimensions];
    for v in vectors {
        for (s, x) in sum.iter_mut().zip(v) {
            *s += *x as f64;
        }
    }
    let norm = sum.iter().map(|v| v * v).sum::<f64>().sqrt();
    (norm > 1e-12).then(|| sum.into_iter().map(|v| (v / norm) as f32).collect())
}
#[cfg(test)]
mod tests {
    use super::*;
    fn entry(cluster: &str, person: Option<&str>) -> GalleryEntry {
        GalleryEntry {
            provisional: false,
            cluster_id: cluster.into(),
            person_id: person.unwrap_or(cluster).into(),
            kind: if person.is_some() {
                PersonKind::Known
            } else {
                PersonKind::Unknown
            },
            centroid: vec![1., 0.],
            exemplars: vec![],
        }
    }
    #[test]
    fn multiple_clusters_for_one_person_do_not_create_ambiguity() {
        assert!(matches!(
            identify(
                &[1., 0.],
                &[entry("a", Some("p")), entry("b", Some("p"))],
                &MatchPolicy::default()
            ),
            Match::Identified { .. }
        ));
        assert_eq!(
            identify(
                &[1., 0.],
                &[entry("a", Some("p")), entry("b", Some("q"))],
                &MatchPolicy::default()
            ),
            Match::Ambiguous
        );
    }
    #[test]
    fn incomplete_gallery_is_not_a_negative_match() {
        let mut bad = entry("bad", Some("p"));
        bad.exemplars.push(vec![0., 0.]);
        assert_eq!(
            recognize(
                &[1., 0.],
                &[entry("good", Some("q")), bad],
                &MatchPolicy::default()
            ),
            Match::Invalid
        );
        assert_eq!(
            identify(&[1.], &[entry("bad", Some("p"))], &MatchPolicy::default()),
            Match::Invalid
        );
    }
    #[test]
    fn invalid_vectors_are_rejected() {
        assert!(!validate_vector(&[f32::NAN, 0.], 2));
        assert!(!validate_vector(&[0., 0.], 2));
        assert_eq!(cosine(&[1.], &[1., 0.]), None);
    }

    #[test]
    fn virtual_entries_are_ignored_during_face_matching() {
        let mut virt = entry("v-cluster", Some("v-person"));
        virt.kind = PersonKind::Virtual;
        assert_eq!(
            identify(&[1., 0.], &[virt.clone()], &MatchPolicy::default()),
            Match::Unmatched
        );
        // A virtual entry cannot compete with or cause ambiguity against a physical person.
        assert_eq!(
            identify(
                &[1., 0.],
                &[entry("known-cluster", Some("alice")), virt],
                &MatchPolicy::default()
            ),
            Match::Identified {
                person_id: "alice".into(),
                cluster_id: "known-cluster".into(),
                score: 1.0,
            }
        );

        // A virtual provisional entry sharing a winning cluster ID cannot force Ambiguous.
        let mut virt_provisional = entry("known-cluster", Some("v-person"));
        virt_provisional.kind = PersonKind::Virtual;
        virt_provisional.provisional = true;
        assert_eq!(
            recognize(
                &[1., 0.],
                &[entry("known-cluster", Some("alice")), virt_provisional],
                &MatchPolicy::default()
            ),
            Match::Identified {
                person_id: "alice".into(),
                cluster_id: "known-cluster".into(),
                score: 1.0,
            }
        );
    }
}

#[cfg(test)]
mod threshold_tests {
    use super::*;
    #[test]
    fn different_acceptance_thresholds_do_not_hide_an_ambiguous_candidate() {
        let entry = |id: &str, person: Option<&str>, cos: f32| GalleryEntry {
            provisional: false,
            cluster_id: id.into(),
            person_id: person.unwrap_or(id).into(),
            kind: if person.is_some() {
                PersonKind::Known
            } else {
                PersonKind::Unknown
            },
            centroid: vec![cos, (1. - cos * cos).sqrt()],
            exemplars: vec![],
        };
        assert_eq!(
            identify(
                &[1., 0.],
                &[
                    entry("known", Some("p"), 0.61),
                    entry("unknown", None, 0.60)
                ],
                &MatchPolicy::default()
            ),
            Match::Ambiguous
        );
    }
}

#[cfg(test)]
mod provisional_tests {
    use super::*;
    fn vector(degrees: f32) -> Vec<f32> {
        vec![degrees.to_radians().cos(), degrees.to_radians().sin()]
    }
    #[test]
    fn provisional_competitor_prevents_false_known_and_cannot_identify_itself() {
        let known = GalleryEntry {
            cluster_id: "known".into(),
            person_id: "alice".into(),
            kind: PersonKind::Known,
            provisional: false,
            centroid: vector(0.),
            exemplars: vec![],
        };
        let provisional = GalleryEntry {
            cluster_id: "candidate".into(),
            person_id: "candidate".into(),
            kind: PersonKind::Unknown,
            provisional: true,
            centroid: vector(55.),
            exemplars: vec![],
        };
        let entries = vec![known, provisional];
        assert!(matches!(
            recognize(&vector(28.), &entries[..1], &MatchPolicy::default()),
            Match::Identified { .. }
        ));
        assert_eq!(
            recognize(&vector(28.), &entries, &MatchPolicy::default()),
            Match::Ambiguous
        );
        assert_eq!(
            recognize(&vector(55.), &entries[1..], &MatchPolicy::default()),
            Match::Ambiguous
        );
        assert!(matches!(
            identify(&vector(55.), &entries[1..], &MatchPolicy::default()),
            Match::Identified { .. }
        ));
    }
}
