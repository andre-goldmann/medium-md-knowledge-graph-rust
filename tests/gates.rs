//! The switch gate for this port: publication-date window, trailing-singular
//! Concepts, combination evidence, and a connection-validity round trip.
//! The window, matcher, and combination cases live next to the modules.
//! This file checks them against the committed vocabulary, settings, and
//! synthetic benchmark.

use std::path::PathBuf;

use knowledge::connection::{build_connection_input, load_pairs_jsonl};
use knowledge::settings::load_settings;
use knowledge::storage::connect_memory;
use knowledge::verifier::{verify, PairRelation};
use knowledge::vocab::{load_merged_vocabulary, mentioned_concepts, resolve_name_or_alias};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn committed_vocabulary_matches_a_trailing_singular_and_not_a_typed_alias() {
    let vocab = load_merged_vocabulary(
        &root().join("config/concepts.yaml"),
        Some(&root().join("config/corpus-vocabulary.yaml")),
    )
    .unwrap();
    let personal = mentioned_concepts("A Personal AI Agent keeps the notes.", &vocab).unwrap();
    assert!(personal.contains("AI Agents"));
    let kubernetes = mentioned_concepts("Kubernetes runs the cluster.", &vocab).unwrap();
    assert!(kubernetes.contains("Kubernetes"));
    let shortened = mentioned_concepts("Kubernete is not a platform.", &vocab).unwrap();
    assert!(!shortened.contains("Kubernetes"));
    assert!(resolve_name_or_alias("AI Agent", &vocab).is_none());
    assert_eq!(
        resolve_name_or_alias("AI agents", &vocab).as_deref(),
        Some("AI Agents")
    );
}

#[test]
fn committed_settings_keep_the_calibrated_relationship_rules() {
    let settings = load_settings(&root().join("config/settings.yaml")).unwrap();
    assert_eq!(settings.pipeline.processing_version, "v4");
    assert_eq!(settings.relationships.minimum_semantic_similarity, 0.58);
    assert_eq!(
        settings.relationships.overlap_minimum_semantic_similarity,
        0.55
    );
    assert_eq!(settings.relationships.overlap_minimum_idf_sum, 2.5);
    assert_eq!(
        settings.relationships.multi_minimum_semantic_similarity,
        0.45
    );
    assert_eq!(settings.relationships.multi_minimum_shared_concepts, 3);
    assert_eq!(settings.relationships.minimum_article_similarity, 0.55);
    assert_eq!(settings.paths.exclude_dirs, vec!["evals".to_string()]);
    assert_eq!(settings.ideas.zai_model, "glm-5.4");
}

#[test]
fn markdowner_browser_helper_preview_and_body_extraction() {
    let output = std::process::Command::new("node")
        .args(["--test", "markdowner/browser.test.mjs"])
        .current_dir(root())
        .output()
        .expect("node");
    assert!(
        output.status.success(),
        "stderr: {}\nstdout: {}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
}

#[test]
fn connection_validity_benchmark_parses_and_synthetic_pairs_round_trip() {
    let benchmark =
        load_pairs_jsonl(&root().join("fixtures/evals/connection-validity.pairs.jsonl")).unwrap();
    assert_eq!(benchmark.len(), 81);
    assert!(benchmark
        .iter()
        .any(|pair| pair.relation == PairRelation::StronglyRelated));

    let synthetic =
        load_pairs_jsonl(&root().join("fixtures/synthetic/connection-validity.pairs.jsonl"))
            .unwrap();
    let conn = connect_memory().unwrap();
    for (path, title) in [
        ("alpha.md", "Alpha"),
        ("beta.md", "Beta"),
        ("gamma.md", "Gamma"),
    ] {
        conn.execute(
            "INSERT INTO articles (path, title, content_hash, created_at, updated_at)
             VALUES (?1, ?2, 'hash', 't', 't')",
            [path, title],
        )
        .unwrap();
    }
    let evidence = r#"[{"type":"SHARED_CONCEPT","concept":"Angular"}]"#;
    conn.execute(
        "INSERT INTO article_relationships
         (source_id, target_id, relationship_type, score, evidence, extraction_method, processing_version)
         VALUES (1, 2, 'RELATED_TO', 0.8, '[]', 'rule', 'v4')",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO article_relationships
         (source_id, target_id, relationship_type, score, evidence, extraction_method, processing_version)
         VALUES (1, 2, 'SHARES_CONCEPT', 0.4, ?1, 'concepts', 'v4')",
        [evidence],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO article_relationships
         (source_id, target_id, relationship_type, score, evidence, extraction_method, processing_version)
         VALUES (1, 3, 'SHARES_CONCEPT', 0.4, ?1, 'concepts', 'v4')",
        [evidence],
    )
    .unwrap();

    let input = build_connection_input(&conn, synthetic, &[]).unwrap();
    let report = verify(Some(&input), None, None);
    let result = report.connection_validity.unwrap();
    assert!(result.pairs[0].passed, "{:?}", result.pairs[0].reasons);
    assert!(result.pairs[1].passed, "{:?}", result.pairs[1].reasons);
    assert!(result.pairs[2].passed, "{:?}", result.pairs[2].reasons);
    assert!(!result.pairs[3].passed);
    assert!(result.pairs[3].reasons[0].contains("missing.md"));
}
