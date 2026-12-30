//! Das Verzeichnis der Bibliotheken und ihrer Musiker, so wie das Programm es
//! führt (instances.rs: Bibliotheken, Zugänge, Tokens in /data/instances.json).
//! Der Server kennt es nur über diese Schnittstelle: die Verwaltung (`/admin`)
//! legt darüber Bibliotheken an und nimmt Musiker auf, ohne dass die
//! Bibliothek (lib) wissen muss, wo das gespeichert wird. Wo niemand ein
//! Verzeichnis meldet (die Desktop-App, ein einzelner Server), gibt es diese
//! Wege nicht, und `/admin` zeigt sie nicht an.

use std::sync::{Arc, OnceLock};

use serde_json::Value;

use crate::{Can, Member};

/// `lib` ist die id einer weiteren Bibliothek; leer: die Hauptbibliothek.
pub trait Directory: Send + Sync {
    /// Alle Bibliotheken, die Hauptbibliothek zuerst, je
    /// `{ id, name, songs, sets, members, devices }` (id leer: die Hauptbibliothek).
    fn libraries(&self) -> Vec<Value>;
    /// Legt eine an: `{ id, name }`.
    fn create_library(&self, name: &str) -> Result<Value, String>;
    fn rename_library(&self, id: &str, name: &str) -> Result<(), String>;
    /// Ein neuer Token; geht auf dem alten kein Gerät mehr hinein.
    fn new_library_token(&self, id: &str) -> Result<String, String>;
    /// Nimmt sie aus dem Dienst; der Ordner bleibt.
    fn remove_library(&self, id: &str) -> Result<(), String>;
    /// Wie viele selbst angelegte Bibliotheken es gibt (signup.rs).
    fn hosted_count(&self) -> usize {
        0
    }
    fn is_hosted(&self, _id: &str) -> bool {
        false
    }
    /// Legt eine selbst angelegte an, in einem neuen Ordner: `{ id, name, token }`.
    fn create_hosted(&self, _name: &str, _email: &str, _quota_mb: u64) -> Result<Value, String> {
        Err("Das geht auf diesem Server nicht.".into())
    }
    /// Gesperrt ist sie nicht erreichbar; der Ordner bleibt.
    fn set_blocked(&self, _id: &str, _blocked: bool) -> Result<(), String> {
        Err("Das geht auf diesem Server nicht.".into())
    }
    /// Löscht eine selbst angelegte samt Ordner, auf Wunsch ihrer Leitung.
    fn delete_hosted(&self, _id: &str) -> Result<(), String> {
        Err("Das geht auf diesem Server nicht.".into())
    }
    /// Der Token der Bibliothek, für den Zugang der Verwalter.
    fn library_token(&self, id: &str) -> Option<String>;
    fn library_name(&self, id: &str) -> Option<String>;

    #[allow(clippy::too_many_arguments)]
    fn add_member(
        &self,
        lib: &str,
        name: &str,
        roles: &[String],
        can: Can,
        plays: bool,
        days: u32,
    ) -> Result<Member, String>;
    #[allow(clippy::too_many_arguments)]
    fn edit_member(
        &self,
        lib: &str,
        id: &str,
        name: &str,
        roles: &[String],
        can: Can,
        plays: bool,
        ai: Option<u32>,
    ) -> Result<(), String>;
    fn set_member_groups(&self, lib: &str, id: &str, groups: &[String]) -> Result<(), String>;
    fn remove_member(&self, lib: &str, id: &str) -> Result<(), String>;
}

static DIRECTORY: OnceLock<Arc<dyn Directory>> = OnceLock::new();

/// Das Programm meldet sein Verzeichnis, einmal.
pub fn set_directory(directory: Arc<dyn Directory>) {
    let _ = DIRECTORY.set(directory);
}

pub fn directory() -> Option<&'static Arc<dyn Directory>> {
    DIRECTORY.get()
}
