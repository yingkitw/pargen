use crate::core::Result;
use crate::analysis::ProcessedGrammar;

pub trait CodeGenerator {
    fn target_language(&self) -> &str;
    fn generate(&self, grammar: &ProcessedGrammar) -> Result<String>;
}
