//! What this computer lets Parachute do. `win::capability` looks; the app
//! says it in words.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Capability {
    /// The screen can be captured.
    pub capture: Result<(), String>,
    /// Other apps' controls can be read.
    pub ui_automation: Result<(), String>,
    /// The hooks that hear Esc and the user's own input can be set.
    pub stop_keys: Result<(), String>,
    /// This program runs elevated. It needs no such right.
    pub administrator: bool,
}
