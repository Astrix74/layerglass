use crate::tools::instruction_patterns::verify;

#[test]
fn instruction_patterns_respect_depth_budget_and_missing_directories() {
    verify(false, super::expand);
}
