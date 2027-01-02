use layerglass_core::SessionCloner;
use std::{fs::File, path::Path, sync::Arc};

pub fn no_database() -> Arc<dyn SessionCloner> {
    struct Files;
    impl SessionCloner for Files {
        fn copy(
            &self,
            _: &File,
            _: Option<&File>,
        ) -> Result<Box<dyn AsRef<Path> + Send>, layerglass_core::SessionError> {
            panic!("JSONL sessions don't need a database copy")
        }
    }
    Arc::new(Files)
}
