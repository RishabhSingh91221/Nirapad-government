//! PostgreSQL store for ontology terms, dataset dependencies and catalogue entries.
//! Dependency edges are added under an advisory lock, so two concurrent edges cannot each pass
//! the cycle check against the same stored state.

use nirapad_domain::catalogue::{Entry, EntryKind};
use nirapad_domain::dependency::{DependencyGraph, GraphError};
use nirapad_domain::ontology::{self, Ontology, OntologyError, Term};
use thiserror::Error;

use crate::db::Db;

const DEPENDENCY_LOCK: i64 = 7_102;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum MetadataError {
    #[error("ontology rule: {0}")]
    Ontology(OntologyError),
    #[error("dependency rule: {0}")]
    Graph(GraphError),
    #[error("dataset code is not valid")]
    BadDatasetCode,
    #[error("dependency is already recorded")]
    Duplicate,
    #[error("store unavailable")]
    Unavailable,
}

fn unavailable<E>(_: E) -> MetadataError {
    MetadataError::Unavailable
}

fn dataset_code_ok(code: &str) -> bool {
    ontology::valid_code(code)
}

pub struct PgMetadataStore {
    db: Db,
}

impl PgMetadataStore {
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    async fn conn(&self) -> Result<deadpool_postgres::Object, MetadataError> {
        self.db.get().await.map_err(unavailable)
    }

    pub async fn ontology(&self) -> Result<Ontology, MetadataError> {
        let c = self.conn().await?;
        let rows = c
            .query(
                "SELECT code, label, parent_code, required_fields FROM ontology_terms ORDER BY code",
                &[],
            )
            .await
            .map_err(unavailable)?;
        // Parents are inserted before children (the FK requires it), so inserting in this order
        // rebuilds the tree. Rows that do not load in one pass are an inconsistent store.
        let mut pending: Vec<Term> = rows
            .iter()
            .map(|r| Term {
                code: r.get(0),
                label: r.get(1),
                parent: r.get(2),
                required_fields: r.get::<_, Vec<String>>(3),
            })
            .collect();
        let mut onto = Ontology::new();
        while !pending.is_empty() {
            let before = pending.len();
            let mut next = Vec::new();
            for t in pending {
                match onto.add(t.clone()) {
                    Ok(()) => {}
                    Err(OntologyError::UnknownParent) => next.push(t),
                    Err(e) => return Err(MetadataError::Ontology(e)),
                }
            }
            if next.len() == before {
                return Err(MetadataError::Ontology(OntologyError::UnknownParent));
            }
            pending = next;
        }
        Ok(onto)
    }

    pub async fn add_term(&self, term: Term, by: i64, now: i64) -> Result<(), MetadataError> {
        let mut onto = self.ontology().await?;
        onto.add(term.clone()).map_err(MetadataError::Ontology)?;
        let c = self.conn().await?;
        c.execute(
            "INSERT INTO ontology_terms (code, label, parent_code, required_fields, created_by, created_at)
             VALUES ($1, $2, $3, $4, $5, $6)",
            &[
                &term.code,
                &term.label,
                &term.parent,
                &term.required_fields,
                &by,
                &now,
            ],
        )
        .await
        .map_err(|_| MetadataError::Duplicate)?;
        Ok(())
    }

    pub async fn dependency_edges(&self) -> Result<Vec<(String, String)>, MetadataError> {
        let c = self.conn().await?;
        let rows = c
            .query(
                "SELECT upstream_code, downstream_code FROM dataset_dependencies ORDER BY 1, 2",
                &[],
            )
            .await
            .map_err(unavailable)?;
        Ok(rows.iter().map(|r| (r.get(0), r.get(1))).collect())
    }

    pub async fn add_dependency(
        &self,
        upstream: &str,
        downstream: &str,
        by: i64,
        now: i64,
    ) -> Result<(), MetadataError> {
        if !dataset_code_ok(upstream) || !dataset_code_ok(downstream) {
            return Err(MetadataError::BadDatasetCode);
        }
        let mut c = self.conn().await?;
        let tx = c.transaction().await.map_err(unavailable)?;
        tx.execute("SELECT pg_advisory_xact_lock($1)", &[&DEPENDENCY_LOCK])
            .await
            .map_err(unavailable)?;
        let rows = tx
            .query(
                "SELECT upstream_code, downstream_code FROM dataset_dependencies",
                &[],
            )
            .await
            .map_err(unavailable)?;
        let mut graph = DependencyGraph::new();
        for r in &rows {
            let a: String = r.get(0);
            let b: String = r.get(1);
            graph.add_edge(&a, &b).map_err(MetadataError::Graph)?;
        }
        graph
            .add_edge(upstream, downstream)
            .map_err(MetadataError::Graph)?;
        tx.execute(
            "INSERT INTO dataset_dependencies (upstream_code, downstream_code, created_by, created_at)
             VALUES ($1, $2, $3, $4)",
            &[&upstream, &downstream, &by, &now],
        )
        .await
        .map_err(|_| MetadataError::Duplicate)?;
        tx.commit().await.map_err(unavailable)?;
        Ok(())
    }

    /// Ontology terms and published dataset codes, as catalogue entries.
    pub async fn catalogue(&self) -> Result<Vec<Entry>, MetadataError> {
        let onto = self.ontology().await?;
        let mut out: Vec<Entry> = onto
            .terms()
            .map(|t| Entry {
                code: t.code.clone(),
                label: t.label.clone(),
                kind: EntryKind::Term,
                tags: t.required_fields.clone(),
            })
            .collect();
        let c = self.conn().await?;
        let rows = c
            .query(
                "SELECT code, title, classification FROM datasets ORDER BY code",
                &[],
            )
            .await
            .map_err(unavailable)?;
        for r in &rows {
            out.push(Entry {
                code: r.get(0),
                label: r.get(1),
                kind: EntryKind::Dataset,
                tags: vec![r.get::<_, String>(2)],
            });
        }
        Ok(out)
    }
}
