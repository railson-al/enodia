use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Causal history of a record: the last sequence seen from each device.
/// Wall clocks are never compared.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionVector(BTreeMap<Uuid, u64>);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Relation {
    Equal,
    /// `self` is part of the other's history.
    Before,
    After,
    Concurrent,
}

impl VersionVector {
    pub fn get(&self, device: Uuid) -> u64 {
        self.0.get(&device).copied().unwrap_or(0)
    }

    pub fn set(&mut self, device: Uuid, sequence: u64) {
        self.0.insert(device, sequence);
    }

    pub fn merge(&mut self, other: &Self) {
        for (device, sequence) in &other.0 {
            let entry = self.0.entry(*device).or_default();
            *entry = (*entry).max(*sequence);
        }
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn relation(&self, other: &Self) -> Relation {
        let covers = |a: &Self, b: &Self| b.0.iter().all(|(d, s)| a.get(*d) >= *s);
        match (covers(self, other), covers(other, self)) {
            (true, true) => Relation::Equal,
            (true, false) => Relation::After,
            (false, true) => Relation::Before,
            (false, false) => Relation::Concurrent,
        }
    }

    /// Whether `other` adds nothing to this history.
    pub fn covers(&self, other: &Self) -> bool {
        matches!(self.relation(other), Relation::Equal | Relation::After)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relations() {
        let (a, b) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let mut x = VersionVector::default();
        let mut y = VersionVector::default();
        assert_eq!(x.relation(&y), Relation::Equal);
        x.set(a, 1);
        assert_eq!(x.relation(&y), Relation::After);
        assert_eq!(y.relation(&x), Relation::Before);
        y.set(b, 1);
        assert_eq!(x.relation(&y), Relation::Concurrent);
        x.merge(&y);
        assert!(x.covers(&y));
        assert_eq!(x.len(), 2);
    }
}
