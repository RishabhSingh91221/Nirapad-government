//! Dependency graph from datasets to subsystems and products (architecture section 13; gap G26).
//!
//! When a dataset version is published, the products that depend on it must be recalculated in
//! an order where every input is ready first. This module answers two questions, purely:
//! which nodes a change reaches, and in what order they must run.
//!
//! Edges point from an input to the node that consumes it. Cycles are refused when an edge is
//! added, so a recalculation can never loop. Ordering uses sorted node names, so the same graph
//! always gives the same order.

use std::collections::{BTreeMap, BTreeSet};

use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum GraphError {
    #[error("a node cannot depend on itself: {0}")]
    SelfEdge(String),
    #[error("the edge {from} -> {to} would create a cycle")]
    Cycle { from: String, to: String },
    #[error("node name is empty")]
    EmptyName,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct DependencyGraph {
    /// input -> consumers
    downstream: BTreeMap<String, BTreeSet<String>>,
    /// consumer -> inputs
    upstream: BTreeMap<String, BTreeSet<String>>,
}

impl DependencyGraph {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds `input -> consumer`. Refuses self-edges, empty names and any edge that closes a cycle.
    pub fn add_edge(&mut self, input: &str, consumer: &str) -> Result<(), GraphError> {
        if input.is_empty() || consumer.is_empty() {
            return Err(GraphError::EmptyName);
        }
        if input == consumer {
            return Err(GraphError::SelfEdge(input.to_string()));
        }
        // The new edge closes a cycle exactly when the consumer already reaches the input.
        if self.reachable(consumer, false).contains(input) {
            return Err(GraphError::Cycle {
                from: input.to_string(),
                to: consumer.to_string(),
            });
        }
        self.downstream
            .entry(input.to_string())
            .or_default()
            .insert(consumer.to_string());
        self.upstream
            .entry(consumer.to_string())
            .or_default()
            .insert(input.to_string());
        Ok(())
    }

    /// Every node reached from `start` by following consumer edges. `start` is not included.
    fn reachable(&self, start: &str, upward: bool) -> BTreeSet<String> {
        let edges = if upward {
            &self.upstream
        } else {
            &self.downstream
        };
        let mut seen = BTreeSet::new();
        let mut stack = vec![start.to_string()];
        while let Some(node) = stack.pop() {
            if let Some(next) = edges.get(&node) {
                for n in next {
                    if seen.insert(n.clone()) {
                        stack.push(n.clone());
                    }
                }
            }
        }
        seen
    }

    /// All nodes a change to `changed` reaches, in an order where each node runs after its
    /// inputs that are also affected. `changed` itself is not included.
    pub fn recalculation_order(&self, changed: &str) -> Vec<String> {
        let affected = self.reachable(changed, false);
        // Kahn's algorithm restricted to the affected set, with sorted tie-breaking.
        // Only inputs that are themselves affected must run first; unaffected inputs are ready.
        let mut indegree: BTreeMap<&str, usize> = BTreeMap::new();
        for n in &affected {
            let waiting = self
                .upstream
                .get(n)
                .map(|ins| ins.iter().filter(|i| affected.contains(*i)).count())
                .unwrap_or(0);
            indegree.insert(n.as_str(), waiting);
        }
        let mut ready: BTreeSet<&str> = indegree
            .iter()
            .filter(|(_, d)| **d == 0)
            .map(|(n, _)| *n)
            .collect();
        let mut order = Vec::with_capacity(affected.len());
        while let Some(&next) = ready.iter().next() {
            ready.remove(next);
            order.push(next.to_string());
            if let Some(consumers) = self.downstream.get(next) {
                for c in consumers {
                    if let Some(d) = indegree.get_mut(c.as_str()) {
                        *d -= 1;
                        if *d == 0 {
                            ready.insert(c.as_str());
                        }
                    }
                }
            }
        }
        order
    }

    /// True when the graph contains no cycle. Edges are refused on insert, so this holds for any
    /// graph built through `add_edge`; it is kept as an independent check for stored graphs.
    pub fn is_acyclic(&self) -> bool {
        let names: BTreeSet<&String> = self.downstream.keys().chain(self.upstream.keys()).collect();
        let mut done: BTreeSet<&str> = BTreeSet::new();
        for start in names {
            if done.contains(start.as_str()) {
                continue;
            }
            // Iterative DFS with an explicit "on stack" set to detect back edges.
            let mut on_stack: BTreeSet<&str> = BTreeSet::new();
            let mut stack: Vec<(&str, bool)> = vec![(start.as_str(), false)];
            while let Some((node, exiting)) = stack.pop() {
                if exiting {
                    on_stack.remove(node);
                    done.insert(node);
                    continue;
                }
                if done.contains(node) {
                    continue;
                }
                if on_stack.contains(node) {
                    return false;
                }
                on_stack.insert(node);
                stack.push((node, true));
                if let Some(next) = self.downstream.get(node) {
                    for n in next {
                        if on_stack.contains(n.as_str()) {
                            return false;
                        }
                        stack.push((n.as_str(), false));
                    }
                }
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn graph(edges: &[(&str, &str)]) -> DependencyGraph {
        let mut g = DependencyGraph::new();
        for (a, b) in edges {
            g.add_edge(a, b).expect("edge accepted");
        }
        g
    }

    #[test]
    fn self_edge_and_empty_names_refused() {
        let mut g = DependencyGraph::new();
        assert_eq!(g.add_edge("a", "a"), Err(GraphError::SelfEdge("a".into())));
        assert_eq!(g.add_edge("", "b"), Err(GraphError::EmptyName));
    }

    #[test]
    fn cycle_closing_edge_refused_and_graph_unchanged() {
        let mut g = graph(&[("dataset:1", "index"), ("index", "hazard")]);
        let before = g.clone();
        let err = g.add_edge("hazard", "dataset:1").expect_err("cycle");
        assert!(matches!(err, GraphError::Cycle { .. }));
        assert_eq!(g, before);
        assert!(g.is_acyclic());
    }

    #[test]
    fn recalculation_reaches_only_downstream_nodes() {
        let g = graph(&[
            ("dataset:rain", "varsha"),
            ("varsha", "hazard"),
            ("dataset:other", "index"),
        ]);
        assert_eq!(
            g.recalculation_order("dataset:rain"),
            vec!["varsha", "hazard"]
        );
        assert!(g.recalculation_order("hazard").is_empty());
    }

    #[test]
    fn inputs_run_before_consumers_in_a_diamond() {
        // a feeds b and c; both feed d. d must come last, b and c in name order.
        let g = graph(&[("a", "c"), ("a", "b"), ("b", "d"), ("c", "d")]);
        assert_eq!(g.recalculation_order("a"), vec!["b", "c", "d"]);
    }

    #[test]
    fn order_is_deterministic_regardless_of_insert_order() {
        let g1 = graph(&[("s", "x"), ("s", "y"), ("x", "z")]);
        let g2 = graph(&[("s", "y"), ("x", "z"), ("s", "x")]);
        assert_eq!(g1.recalculation_order("s"), g2.recalculation_order("s"));
    }

    #[test]
    fn unaffected_input_of_an_affected_node_is_not_waited_for() {
        // d depends on a (changed) and on e (not affected). d must still run.
        let g = graph(&[("a", "d"), ("e", "d")]);
        assert_eq!(g.recalculation_order("a"), vec!["d"]);
    }
}
