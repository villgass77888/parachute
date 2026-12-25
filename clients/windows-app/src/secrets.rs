//! Where provider keys are kept. The app uses Windows Credential Manager
//! (`win::cred_manager`); tests use [`Fake`].

use std::cell::RefCell;
use std::collections::BTreeMap;

pub use freefall_windows::secret::Secret;

/// Every key variable the brain reads: `DEFAULT_KEY_ENVS` in
/// `src/freefall/config.py`, in its order. A test holds the two together.
pub const KEY_NAMES: [&str; 14] = [
    "OPENAI_API_KEY",
    "ANTHROPIC_API_KEY",
    "CLAUDE_API_KEY",
    "GEMINI_API_KEY",
    "GOOGLE_API_KEY",
    "OPENROUTER_API_KEY",
    "DEEPSEEK_API_KEY",
    "AI_GATEWAY_API_KEY",
    "OPENAI_COMPATIBLE_API_KEY",
    "OLLAMA_API_KEY",
    "DEEPGRAM_API_KEY",
    "TYPESAFE_API_KEY",
    "DASHSCOPE_API_KEY",
    "FREEFALL_DEXTER_KEY",
];

/// Errors never contain a key.
pub trait SecretStore {
    fn save(&self, name: &str, key: &Secret) -> Result<(), String>;
    fn has(&self, name: &str) -> Result<bool, String> {
        Ok(self.read(name)?.is_some())
    }
    /// None: not set.
    fn read(&self, name: &str) -> Result<Option<Secret>, String>;
    /// Fine when it is not set.
    fn delete(&self, name: &str) -> Result<(), String>;
    /// The names of the saved keys, in order.
    fn names(&self) -> Result<Vec<String>, String>;
    fn delete_all(&self) -> Result<(), String> {
        self.names()?.iter().try_for_each(|name| self.delete(name))
    }
}

/// In memory, for tests and the self-test.
#[derive(Default)]
pub struct Fake(RefCell<BTreeMap<String, Secret>>);

impl SecretStore for Fake {
    fn save(&self, name: &str, key: &Secret) -> Result<(), String> {
        self.0.borrow_mut().insert(name.into(), key.clone());
        Ok(())
    }
    fn read(&self, name: &str) -> Result<Option<Secret>, String> {
        Ok(self.0.borrow().get(name).cloned())
    }
    fn delete(&self, name: &str) -> Result<(), String> {
        self.0.borrow_mut().remove(name);
        Ok(())
    }
    fn names(&self) -> Result<Vec<String>, String> {
        Ok(self.0.borrow().keys().cloned().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_names_are_the_ones_the_brain_reads() {
        let config = include_str!("../../../src/freefall/config.py");
        let start = config.find("DEFAULT_KEY_ENVS: ").unwrap();
        let block = &config[start..start + config[start..].find("\n}").unwrap()];
        let names: Vec<&str> = block
            .lines()
            .filter(|line| !line.trim_start().starts_with('#'))
            .flat_map(|line| line.split('"').skip(1).step_by(2))
            .filter(|word| word.contains('_') && word.chars().all(|c| c.is_ascii_uppercase() || c == '_'))
            .collect();
        assert_eq!(names, KEY_NAMES);
    }

    #[test]
    fn a_key_is_saved_replaced_and_deleted() {
        let store = Fake::default();
        let key = |word: &str| Secret::new([word, "value"].join("-")).unwrap();
        assert_eq!(store.read("OPENAI_API_KEY"), Ok(None));
        store.save("OPENAI_API_KEY", &key("one")).unwrap();
        store.save("OPENAI_API_KEY", &key("two")).unwrap();
        store.save("GEMINI_API_KEY", &key("three")).unwrap();
        assert_eq!(store.read("OPENAI_API_KEY"), Ok(Some(key("two"))));
        assert_eq!(store.names().unwrap(), ["GEMINI_API_KEY", "OPENAI_API_KEY"]);
        store.delete("OPENAI_API_KEY").unwrap();
        store.delete("OPENAI_API_KEY").unwrap();
        assert_eq!(store.has("OPENAI_API_KEY"), Ok(false));
        store.delete_all().unwrap();
        assert_eq!(store.names().unwrap(), Vec::<String>::new());
    }
}
