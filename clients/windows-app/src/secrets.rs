//! Where provider keys are kept. The app uses Windows Credential Manager
//! (`win::cred_manager`); tests use [`Fake`].

use std::cell::RefCell;
use std::collections::BTreeMap;

use crate::seal;

pub use freefall_windows::secret::Secret;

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
    /// All but the seal: it opens nothing, and without it the memory and the
    /// switches would look as if another program had changed them.
    fn delete_all(&self) -> Result<(), String> {
        let names = self.names()?;
        let keys = names.iter().filter(|name| *name != seal::NAME);
        keys.into_iter().try_for_each(|name| self.delete(name))
    }
}

impl<S: SecretStore> SecretStore for std::rc::Rc<S> {
    fn save(&self, name: &str, key: &Secret) -> Result<(), String> {
        (**self).save(name, key)
    }
    fn read(&self, name: &str) -> Result<Option<Secret>, String> {
        (**self).read(name)
    }
    fn delete(&self, name: &str) -> Result<(), String> {
        (**self).delete(name)
    }
    fn names(&self) -> Result<Vec<String>, String> {
        (**self).names()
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
        seal::key(&store).unwrap();
        store.delete_all().unwrap();
        assert_eq!(store.names().unwrap(), [seal::NAME]);
    }
}
