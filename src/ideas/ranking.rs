//! Rank published Ideas: rating first, then Combinations, then name.

use super::model::Idea;

pub fn select_published(
    ideas: &[Idea],
    max_ideas: i64,
) -> (Vec<Idea>, Vec<(String, String)>, usize) {
    let mut ordered = ideas.to_vec();
    ordered.sort_by(|left, right| {
        right
            .rating
            .cmp(&left.rating)
            .then((!left.is_combination()).cmp(&(!right.is_combination())))
            .then(left.name.cmp(&right.name))
    });
    let limit = usize::try_from(max_ideas).unwrap_or(0);
    let mut kept = Vec::new();
    let mut skipped = Vec::new();
    let mut over_cap = 0usize;
    let mut singles: Vec<(String, usize)> = Vec::new();
    let mut combination_sets: Vec<Vec<String>> = Vec::new();
    for idea in ordered {
        if kept.len() >= limit {
            over_cap += 1;
            continue;
        }
        if idea.is_combination() {
            let mut article_set = idea.articles.clone();
            article_set.sort();
            if combination_sets.iter().any(|stored| stored == &article_set) {
                let named = article_set
                    .iter()
                    .map(|path| format!("'{path}'"))
                    .collect::<Vec<_>>()
                    .join(" + ");
                skipped.push((
                    idea.name,
                    format!("the set of Articles {named} already has a Combination"),
                ));
                continue;
            }
            combination_sets.push(article_set);
            kept.push(idea);
            continue;
        }
        let article = idea.articles.first().cloned().unwrap_or_default();
        let count = singles
            .iter()
            .find(|(path, _)| path == &article)
            .map(|(_, count)| *count)
            .unwrap_or(0);
        if count >= 2 {
            skipped.push((
                idea.name,
                format!("the Article '{article}' already has two Single-article Ideas"),
            ));
            continue;
        }
        if let Some((_, stored)) = singles.iter_mut().find(|(path, _)| path == &article) {
            *stored += 1;
        } else {
            singles.push((article, 1));
        }
        kept.push(idea);
    }
    (kept, skipped, over_cap)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn idea(name: &str, rating: i64, articles: &[&str]) -> Idea {
        Idea {
            name: name.into(),
            pitch: String::new(),
            problem: String::new(),
            solution: String::new(),
            building_blocks: vec![],
            target_group: String::new(),
            monetization: String::new(),
            mvp_scope: String::new(),
            effort: String::new(),
            rating,
            rating_rationale: String::new(),
            articles: articles.iter().map(|path| (*path).to_string()).collect(),
            platform_fit: String::new(),
            pair_evidence: vec![],
            builds_on: String::new(),
        }
    }

    #[test]
    fn the_cap_and_the_per_article_limit_skip_without_filling_the_cap_twice() {
        let ideas = vec![
            idea("High", 5, &["a.md"]),
            idea("Also", 5, &["a.md"]),
            idea("Third", 4, &["a.md"]),
            idea("Other", 4, &["b.md"]),
            idea("Pair", 4, &["a.md", "b.md"]),
            idea("Low", 1, &["c.md"]),
        ];
        let (kept, skipped, over_cap) = select_published(&ideas, 5);
        assert_eq!(
            kept.iter().map(|idea| idea.name.as_str()).collect::<Vec<_>>(),
            vec!["Also", "High", "Pair", "Other", "Low"]
        );
        assert_eq!(skipped[0].0, "Third");
        assert!(skipped[0].1.contains("two Single-article Ideas"));
        assert_eq!(over_cap, 0);
    }
}
