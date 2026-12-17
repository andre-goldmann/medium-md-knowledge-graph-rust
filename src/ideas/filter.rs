//! Which Articles may ground Ideas when `--concept` is set.

use std::collections::{BTreeMap, BTreeSet};

use rusqlite::Connection;

use crate::vocab::normalize_label;

use super::model::FilterHit;

pub const EXACT: &str = "exact";
pub const CLOSE_VARIANT: &str = "close_variant";
pub const NO_MATCH: &str = "no_match";

pub struct ConceptFilterResult {
    pub hits: Vec<FilterHit>,
    pub eligible_article_paths: BTreeSet<String>,
}

impl ConceptFilterResult {
    pub fn selected_any(&self) -> bool {
        !self.eligible_article_paths.is_empty()
    }

    pub fn unmatched_words(&self) -> Vec<String> {
        self.hits
            .iter()
            .filter(|hit| hit.kind == NO_MATCH)
            .map(|hit| hit.word.clone())
            .collect()
    }

    pub fn matched_concepts(&self) -> Vec<String> {
        let mut names = Vec::new();
        for hit in &self.hits {
            if !hit.concept.is_empty() && !names.contains(&hit.concept) {
                names.push(hit.concept.clone());
            }
        }
        names
    }
}

pub fn resolve_concept_filter(
    conn: &Connection,
    words: &[String],
    article_paths_by_id: &BTreeMap<i64, String>,
) -> Result<ConceptFilterResult, String> {
    let mut names_by_id: BTreeMap<i64, String> = BTreeMap::new();
    let mut by_name: BTreeMap<String, i64> = BTreeMap::new();
    let mut by_alias: BTreeMap<String, i64> = BTreeMap::new();
    let mut stmt = conn
        .prepare(
            "SELECT c.id, c.name, ca.alias
             FROM concepts c
             LEFT JOIN concept_aliases ca ON ca.concept_id = c.id
             WHERE c.status = 'approved'
             ORDER BY c.id, ca.id",
        )
        .map_err(|err| err.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
            ))
        })
        .map_err(|err| err.to_string())?;
    for row in rows {
        let (id, name, alias) = row.map_err(|err| err.to_string())?;
        names_by_id.insert(id, name.clone());
        by_name.entry(normalize_label(&name)).or_insert(id);
        if let Some(alias) = alias {
            if !alias.is_empty() {
                by_alias.entry(normalize_label(&alias)).or_insert(id);
            }
        }
    }
    drop(stmt);
    let mentions = approved_names_by_article(conn)?;
    let mut hits = Vec::new();
    let mut eligible_ids = BTreeSet::new();
    let mut seen = BTreeSet::new();
    for word in words {
        let normalized = normalize_label(word);
        if normalized.is_empty() || !seen.insert(normalized.clone()) {
            continue;
        }
        if let Some(concept_id) = by_name.get(&normalized) {
            hits.push(FilterHit {
                word: word.clone(),
                kind: EXACT.into(),
                concept: names_by_id[concept_id].clone(),
            });
            add_mentions(*concept_id, &names_by_id, &mentions, article_paths_by_id, &mut eligible_ids);
        } else if let Some(concept_id) = by_alias.get(&normalized) {
            hits.push(FilterHit {
                word: word.clone(),
                kind: CLOSE_VARIANT.into(),
                concept: names_by_id[concept_id].clone(),
            });
            add_mentions(*concept_id, &names_by_id, &mentions, article_paths_by_id, &mut eligible_ids);
        } else {
            hits.push(FilterHit {
                word: word.clone(),
                kind: NO_MATCH.into(),
                concept: String::new(),
            });
        }
    }
    let eligible_article_paths = eligible_ids
        .iter()
        .filter_map(|id| article_paths_by_id.get(id).cloned())
        .collect();
    Ok(ConceptFilterResult {
        hits,
        eligible_article_paths,
    })
}

fn add_mentions(
    concept_id: i64,
    names_by_id: &BTreeMap<i64, String>,
    mentions: &BTreeMap<i64, BTreeSet<String>>,
    article_paths_by_id: &BTreeMap<i64, String>,
    eligible_ids: &mut BTreeSet<i64>,
) {
    let Some(name) = names_by_id.get(&concept_id) else {
        return;
    };
    for (article_id, names) in mentions {
        if article_paths_by_id.contains_key(article_id) && names.contains(name) {
            eligible_ids.insert(*article_id);
        }
    }
}

fn approved_names_by_article(conn: &Connection) -> Result<BTreeMap<i64, BTreeSet<String>>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT ch.article_id, c.name
             FROM chunk_concepts cc
             JOIN chunks ch ON ch.id = cc.chunk_id
             JOIN concepts c ON c.id = cc.concept_id
             WHERE c.status = 'approved'
             UNION
             SELECT ac.article_id, c.name
             FROM article_concepts ac
             JOIN concepts c ON c.id = ac.concept_id
             WHERE c.status = 'approved'",
        )
        .map_err(|err| err.to_string())?;
    let rows = stmt
        .query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)))
        .map_err(|err| err.to_string())?;
    let mut mentions: BTreeMap<i64, BTreeSet<String>> = BTreeMap::new();
    for row in rows {
        let (article_id, name) = row.map_err(|err| err.to_string())?;
        mentions.entry(article_id).or_default().insert(name);
    }
    Ok(mentions)
}
