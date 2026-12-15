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
            [
                "xdog".into(),
                "fetch".into(),
                "https://invalid.example/".into()
            ],
            &mut Noop
        ),
        2
    );
}
