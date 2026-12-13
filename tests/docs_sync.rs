//! Docs-sync checks: `SUPPORTED_LANGUAGES` and each target's file
//! extension must stay documented in SPEC.md's target table. Fails when
//! a target is added/renamed without updating the spec.

use pargen::codegen::{get_generator, SUPPORTED_LANGUAGES};

#[test]
fn spec_documents_every_supported_language() {
    let spec = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/SPEC.md"))
        .expect("read SPEC.md");
    for lang in SUPPORTED_LANGUAGES {
        let generator = get_generator(lang).unwrap();
        let ext = generator.file_extension();
        // The spec table row for this target carries both the canonical
        // CLI flag and the output extension on one line.
        let documented = spec.lines().any(|line| {
            line.contains(&format!("`{lang}`")) && line.contains(ext)
        });
        assert!(
            documented,
            "SPEC.md has no target-table row for `{lang}` with extension `{ext}`"
        );
    }
}
