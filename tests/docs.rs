const EXAMPLE: &str = include_str!("../examples/notify.rs");
const README: &str = include_str!("../README.md");
const PAGE: &str = include_str!("../docs/notify.md");

#[test]
fn the_notify_page_shows_the_example_pito_notify_builds() {
    assert!(
        PAGE.contains(&format!("```rust\n{EXAMPLE}```\n")),
        "docs/notify.md and examples/notify.rs differ"
    );
}

#[test]
fn the_readme_shows_the_example_pito_notify_builds() {
    assert!(
        README.contains(&format!("```rust\n{EXAMPLE}```\n")),
        "README.md and examples/notify.rs differ"
    );
}

#[test]
fn the_docs_and_changelog_carry_the_crate_version() {
    let version = env!("CARGO_PKG_VERSION");
    let pin = format!("tag = \"v{version}\"");
    assert!(README.contains(&pin), "README.md does not pin v{version}");
    assert!(
        PAGE.contains(&pin),
        "docs/notify.md does not pin v{version}"
    );
    let changelog = include_str!("../CHANGELOG.md");
    assert!(
        changelog.contains(&format!("\n## {version}\n")),
        "CHANGELOG.md has no ## {version} section"
    );
}
