//! Wire types for sign-in and the people directory.

use serde::{Deserialize, Serialize};

use crate::node::NodeRef;
use crate::roles::{Principal, Role};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoginRequest {
    pub email: String,
    pub password: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenPair {
    /// Short-lived bearer token for API calls.
    pub access: String,
    /// Long-lived token, kept in the OS credential store and rotated on use.
    pub refresh: String,
    pub access_expires_in_secs: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoginResponse {
    pub tokens: TokenPair,
    pub principal: Principal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RefreshRequest {
    pub refresh: String,
}

/// A person as the directory shows them. Never carries credentials.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersonDto {
    pub id: NodeRef,
    pub name: String,
    pub email: String,
    pub roles: Vec<Role>,
    pub active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewPerson {
    pub name: String,
    pub email: String,
    pub password: String,
    pub roles: Vec<Role>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UpdatePerson {
    pub name: Option<String>,
    pub roles: Option<Vec<Role>>,
    pub active: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetPassword {
    pub password: String,
}

/// A person's own UI preferences (`GET/PUT /api/me/prefs`). Stored as a
/// compact node in the graph; this JSON is only the wire form.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Prefs {
    /// Home dashboard ids the person turned off. New dashboards stay
    /// visible until hidden.
    #[serde(default)]
    pub hidden_home_dashboards: Vec<String>,
    /// The prefs node's graph version: 0 until the person first saves.
    /// Send it back as `?version=` so a save on top of another is refused.
    #[serde(default)]
    pub version: u64,
}

/// What the caller is paid an hour (`GET/PUT /api/me/pay-rate`), so their
/// timer can show what they are making. They set it themselves, and no route
/// gives it to anyone else, administrators included.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PayRate {
    /// None when they have not set one, or to stop showing an amount.
    #[serde(default)]
    pub hourly: Option<rust_decimal::Decimal>,
}

/// Change-feed key for one person's prefs.
pub fn prefs_key(person: NodeRef) -> String {
    format!("me/prefs/{person}")
}
