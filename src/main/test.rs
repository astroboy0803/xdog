use super::run_main_with;
use std::path::Path;
use xdog::{
    cli::FetchBackend,
    x::{FetchOptions, XDocument, XError},
};
struct Noop;
impl FetchBackend for Noop {
    fn fetch(
        &mut self,
        _: &str,
        _: FetchOptions,
        _: &Path,
        _: Option<&Path>,
        _: bool,
        _: bool,
    ) -> Result<XDocument, XError> {
        Err(XError::Failed)
    }
    fn login(&mut self, _: &Path, _: Option<&Path>, _: bool) -> Result<(), String> {
        Ok(())
    }
}
#[test]
fn main_maps_invalid_url_to_semantic_exit_code() {
    assert_eq!(
        run_main_with(
            vec![
                "xdog".into(),
                "fetch".into(),
                "https://invalid.example/".into()
            ],
            &mut Noop
        ),
        2
    );
}

#[test]
fn main_emits_help_and_version_with_success_codes() {
    assert_eq!(
        run_main_with(vec!["xdog".into(), "--help".into()], &mut Noop),
        0
    );
    assert_eq!(
        run_main_with(vec!["xdog".into(), "--version".into()], &mut Noop),
        0
    );
}
