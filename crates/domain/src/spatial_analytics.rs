//! Deterministic spatial analytics for GAMYA and SHAHR-SAANS.
//! GIS-heavy coordinate transforms remain in the server/GDAL boundary.

use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BinaryHeap};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Edge {
    pub from: i64,
    pub to: i64,
    pub cost: f64,
    pub directed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnalyticsError {
    InvalidInput,
    Unreachable,
}

#[derive(Debug, Clone)]
struct QueueItem {
    node: i64,
    cost: i64,
}

impl PartialEq for QueueItem {
    fn eq(&self, other: &Self) -> bool {
        self.cost == other.cost && self.node == other.node
    }
}

impl Eq for QueueItem {}

impl PartialOrd for QueueItem {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for QueueItem {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .cost
            .cmp(&self.cost)
            .then_with(|| other.node.cmp(&self.node))
    }
}

pub fn shortest_path(
    nodes: &[i64],
    edges: &[Edge],
    start: i64,
    goal: i64,
) -> Result<Vec<i64>, AnalyticsError> {
    if nodes.is_empty() || !nodes.contains(&start) || !nodes.contains(&goal) {
        return Err(AnalyticsError::InvalidInput);
    }
    if start == goal {
        return Ok(vec![start]);
    }
    let mut adjacency: BTreeMap<i64, Vec<(i64, i64)>> = BTreeMap::new();
    for node in nodes {
        adjacency.entry(*node).or_default();
    }
    for edge in edges {
        if !edge.cost.is_finite()
            || edge.cost < 0.0
            || !adjacency.contains_key(&edge.from)
            || !adjacency.contains_key(&edge.to)
        {
            return Err(AnalyticsError::InvalidInput);
        }
        let cost = (edge.cost * 1_000.0).round() as i64;
        adjacency
            .entry(edge.from)
            .or_default()
            .push((edge.to, cost));
        if !edge.directed {
            adjacency
                .entry(edge.to)
                .or_default()
                .push((edge.from, cost));
        }
    }
    let mut dist: BTreeMap<i64, i64> = BTreeMap::new();
    let mut previous: BTreeMap<i64, i64> = BTreeMap::new();
    let mut heap = BinaryHeap::new();
    dist.insert(start, 0);
    heap.push(QueueItem {
        node: start,
        cost: 0,
    });
    while let Some(current) = heap.pop() {
        if current.node == goal {
            break;
        }
        if dist.get(&current.node).copied() != Some(current.cost) {
            continue;
        }
        for (next, cost) in &adjacency[&current.node] {
            let candidate = current.cost.saturating_add(*cost);
            if candidate < dist.get(next).copied().unwrap_or(i64::MAX) {
                dist.insert(*next, candidate);
                previous.insert(*next, current.node);
                heap.push(QueueItem {
                    node: *next,
                    cost: candidate,
                });
            }
        }
    }
    if !dist.contains_key(&goal) {
        return Err(AnalyticsError::Unreachable);
    }
    let mut path = vec![goal];
    let mut current = goal;
    while current != start {
        let Some(&parent) = previous.get(&current) else {
            return Err(AnalyticsError::Unreachable);
        };
        path.push(parent);
        current = parent;
    }
    path.reverse();
    Ok(path)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ObservationPoint {
    pub lon: f64,
    pub lat: f64,
    pub value: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IdwSurfacePoint {
    pub lon: f64,
    pub lat: f64,
    pub estimated: f64,
    pub uncertainty: f64,
}

pub fn idw_surface(
    observations: &[ObservationPoint],
    targets: &[(f64, f64)],
    power: f64,
    max_distance: Option<f64>,
) -> Result<Vec<IdwSurfacePoint>, AnalyticsError> {
    if observations.is_empty() || power <= 0.0 || !power.is_finite() || targets.is_empty() {
        return Err(AnalyticsError::InvalidInput);
    }
    let mut out = Vec::with_capacity(targets.len());
    for &(lon, lat) in targets {
        let mut weighted = 0.0;
        let mut weight_total = 0.0;
        for point in observations {
            if !point.lon.is_finite() || !point.lat.is_finite() || !point.value.is_finite() {
                return Err(AnalyticsError::InvalidInput);
            }
            let distance = ((lon - point.lon).powi(2) + (lat - point.lat).powi(2)).sqrt();
            if let Some(limit) = max_distance {
                if distance > limit {
                    continue;
                }
            }
            if distance == 0.0 {
                weighted = point.value;
                weight_total = 1.0;
                break;
            }
            let weight = 1.0 / distance.powf(power);
            weighted += point.value * weight;
            weight_total += weight;
        }
        if weight_total == 0.0 {
            continue;
        }
        let estimated = weighted / weight_total;
        let residual = observations
            .iter()
            .filter(|point| {
                max_distance.map_or(true, |limit| {
                    ((lon - point.lon).powi(2) + (lat - point.lat).powi(2)).sqrt() <= limit
                })
            })
            .map(|point| (point.value - estimated).powi(2))
            .sum::<f64>();
        let uncertainty = (residual / observations.len().max(1) as f64).sqrt();
        out.push(IdwSurfacePoint {
            lon,
            lat,
            estimated,
            uncertainty,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortest_path_finds_a_deterministic_route() {
        let nodes = vec![1, 2, 3, 4];
        let edges = vec![
            Edge {
                from: 1,
                to: 2,
                cost: 1.0,
                directed: false,
            },
            Edge {
                from: 2,
                to: 3,
                cost: 1.0,
                directed: false,
            },
            Edge {
                from: 1,
                to: 4,
                cost: 2.5,
                directed: false,
            },
            Edge {
                from: 4,
                to: 3,
                cost: 1.0,
                directed: false,
            },
        ];
        assert_eq!(shortest_path(&nodes, &edges, 1, 3).unwrap(), vec![1, 2, 3]);
        assert_eq!(shortest_path(&nodes, &edges, 3, 3).unwrap(), vec![3]);
    }

    #[test]
    fn unreachable_path_is_explicit() {
        let nodes = vec![1, 2];
        assert_eq!(
            shortest_path(
                &nodes,
                &[Edge {
                    from: 1,
                    to: 1,
                    cost: 1.0,
                    directed: true
                }],
                1,
                2
            ),
            Err(AnalyticsError::Unreachable)
        );
    }

    #[test]
    fn idw_returns_uncertainty_and_exact_match() {
        let points = vec![
            ObservationPoint {
                lon: 0.0,
                lat: 0.0,
                value: 100.0,
            },
            ObservationPoint {
                lon: 1.0,
                lat: 0.0,
                value: 200.0,
            },
        ];
        let exact = idw_surface(&points, &[(0.0, 0.0)], 2.0, None).unwrap();
        assert_eq!(exact[0].estimated, 100.0);
        let mid = idw_surface(&points, &[(0.5, 0.0)], 2.0, None).unwrap();
        assert_eq!(mid[0].estimated, 150.0);
        assert!(mid[0].uncertainty > 0.0);
    }
}
