//! Starter ($1) vs Full Unlock ($29.9 one-time) entitlement state, persistence, and centralized feature gates.
//!
//! Single Rust-side source of truth matching `crates/site-gen/pages/pricing.html`:
//! - **Starter ($1)**: local speech & live board, 1 active meeting at a time, General scene pack,
//!   PNG & Markdown exports. Existing meetings are **never** locked, hidden, or deleted.
//! - **Full Unlock ($29.9 one-time)**: unlimited meetings, local meeting search, all scene packs,
//!   Paper Studio (PDF/arXiv/margins), LAN share & extended display, all export formats, and BYOK remote endpoints.
//!
//! Persistence stores `entitlement.json` inside [`crate::settings::config_dir`] with a SHA-256 tamper-evident
//! integrity tag so offline unlocked users stay unlocked with no network required.

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, OpenOptions};
use std::io::Write;
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// StoreKit 2 non-consumable product identifier for the one-time Full Unlock ($29.9).
pub const FULL_UNLOCK_PRODUCT_ID: &str = "app.alcyo.board.unlock.full";

/// Filename stored in [`crate::settings::config_dir`].
const FILE_NAME: &str = "entitlement.json";

/// Domain-separation salt for the local tamper-evident SHA-256 integrity tag.
const INTEGRITY_SALT: &str = "alcyo.entitlement.mac.v1:9f3c2d7b8a14e6c0";

/// Domain-separation salt for deterministic offline license key checksums.
const LICENSE_SALT: &str = "alcyo.license.checksum.v1:4e81b2a7d5c9f013";

/// Unambiguous uppercase alphanumeric alphabet used for license key segments.
const LICENSE_ALPHABET: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    Starter,
    Full,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnlockSource {
    StoreKit,
    LicenseKey,
    DevPreview,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntitlementRecord {
    pub tier: Tier,
    pub source: Option<UnlockSource>,
    pub transaction_id: Option<String>,
    pub purchased_at: Option<String>,
    pub mac: String,
}

impl EntitlementRecord {
    /// A default Starter record with a valid integrity tag.
    pub fn starter() -> Self {
        let mut rec = Self {
            tier: Tier::Starter,
            source: None,
            transaction_id: None,
            purchased_at: None,
            mac: String::new(),
        };
        rec.mac = rec.compute_mac();
        rec
    }

    fn compute_mac(&self) -> String {
        let tier = match self.tier {
            Tier::Starter => "starter",
            Tier::Full => "full",
        };
        let source = match self.source {
            None => "",
            Some(UnlockSource::StoreKit) => "store_kit",
            Some(UnlockSource::LicenseKey) => "license_key",
            Some(UnlockSource::DevPreview) => "dev_preview",
        };
        let tx = self.transaction_id.as_deref().unwrap_or("");
        let at = self.purchased_at.as_deref().unwrap_or("");
        let mut hasher = Sha256::new();
        hasher.update(INTEGRITY_SALT.as_bytes());
        hasher.update(b"\0");
        hasher.update(tier.as_bytes());
        hasher.update(b"\0");
        hasher.update(source.as_bytes());
        hasher.update(b"\0");
        hasher.update(tx.as_bytes());
        hasher.update(b"\0");
        hasher.update(at.as_bytes());
        hasher.update(b"\0");
        hasher.update(FULL_UNLOCK_PRODUCT_ID.as_bytes());
        hex_lower(&hasher.finalize())
    }

    fn verify_mac(&self) -> bool {
        let expected = self.compute_mac();
        constant_time_eq(self.mac.as_bytes(), expected.as_bytes())
    }

    fn reseal(&mut self) {
        self.mac = self.compute_mac();
    }
}

/// Features checked through [`EntitlementState::check`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Feature {
    /// Creating another meeting while `active_count` meetings already exist.
    /// Existing meetings are never locked, hidden, or deleted.
    ExtraMeetings { active_count: usize },
    /// Local meeting search across saved meetings.
    MeetingSearch,
    /// Non-general scene packs & LoRA adapters (`"general"` or empty stays free in Starter).
    ScenePack(String),
    /// Paper Studio (PDF/arXiv import, custom margins, crop cards).
    PaperStudio,
    /// LAN browser sharing and extended-display presentation.
    ShareAndPresent,
    /// Export format extension/name (Starter allows `"png"`, `"md"`, `"markdown"` case-insensitively).
    ExportFormat(String),
    /// Optional BYOK remote model endpoints.
    RemoteModel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GateDecision {
    pub allowed: bool,
    pub reason_key: &'static str,
}

impl GateDecision {
    const fn allow() -> Self {
        Self { allowed: true, reason_key: "" }
    }

    const fn deny(reason_key: &'static str) -> Self {
        Self { allowed: false, reason_key }
    }
}

/// Live entitlement state held by the UI workbench.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntitlementState {
    pub record: EntitlementRecord,
    /// Dev/preview override to simulate Starter enforcement even on a Full or non-App-Store build.
    pub simulate_starter: bool,
    /// True if `entitlement.json` existed on disk but failed JSON parsing or MAC verification.
    pub tampered: bool,
}

impl EntitlementState {
    /// Whether this binary was compiled with `ALCYO_APP_STORE=1`.
    pub fn app_store_build() -> bool {
        option_env!("ALCYO_APP_STORE") == Some("1")
    }

    /// Path to `entitlement.json` inside [`crate::settings::config_dir`].
    pub fn path() -> Result<PathBuf> {
        Ok(crate::settings::config_dir()?.join(FILE_NAME))
    }

    /// Load entitlement state from `entitlement.json`, safely falling back to Starter if missing or tampered.
    pub fn load() -> Self {
        match Self::path() {
            Ok(path) => Self::load_from(&path),
            Err(_) => Self {
                record: EntitlementRecord::starter(),
                simulate_starter: false,
                tampered: false,
            },
        }
    }

    /// Load entitlement state from an explicit file path (for tests and isolated stores).
    pub fn load_from(path: &Path) -> Self {
        let Ok(text) = fs::read_to_string(path) else {
            return Self {
                record: EntitlementRecord::starter(),
                simulate_starter: false,
                tampered: false,
            };
        };
        match serde_json::from_str::<EntitlementRecord>(&text) {
            Ok(record) if record.verify_mac() => Self {
                record,
                simulate_starter: false,
                tampered: false,
            },
            _ => Self {
                record: EntitlementRecord::starter(),
                simulate_starter: false,
                tampered: true,
            },
        }
    }

    /// Persist `self.record` atomically to `entitlement.json`.
    pub fn save(&mut self) -> Result<()> {
        let path = Self::path()?;
        self.save_to(&path)
    }

    /// Persist `self.record` atomically to an explicit path with private file permissions on Unix.
    pub fn save_to(&mut self, path: &Path) -> Result<()> {
        self.record.reseal();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
        }
        let text = serde_json::to_string_pretty(&self.record)?;
        let tmp = path.with_extension("json.tmp");
        let _ = fs::remove_file(&tmp);
        let mut options = OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(unix)]
        options.mode(0o600);
        let mut file = options.open(&tmp).with_context(|| format!("creating {}", tmp.display()))?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        fs::rename(&tmp, path).with_context(|| format!("saving {}", path.display()))?;
        self.tampered = false;
        Ok(())
    }

    /// True when the user holds Full Unlock and is not simulating Starter preview mode.
    pub fn is_full(&self) -> bool {
        self.record.tier == Tier::Full && !self.simulate_starter
    }

    /// True when Starter gating should be enforced:
    /// `ALCYO_APP_STORE=1` at compile time, `ALCYO_PAYWALL=1` at runtime, or `simulate_starter` preview flag.
    pub fn enforcement_active(&self) -> bool {
        Self::app_store_build()
            || std::env::var("ALCYO_PAYWALL").as_deref() == Ok("1")
            || self.simulate_starter
    }

    /// Centralized feature gate matching `crates/site-gen/pages/pricing.html`.
    pub fn check(&self, feature: Feature) -> GateDecision {
        if self.is_full() || !self.enforcement_active() {
            return GateDecision::allow();
        }
        match feature {
            Feature::ExtraMeetings { active_count } => {
                if active_count < 1 {
                    GateDecision::allow()
                } else {
                    GateDecision::deny("unlock-reason-meetings")
                }
            }
            Feature::MeetingSearch => GateDecision::deny("unlock-reason-search"),
            Feature::ScenePack(id) => {
                let normalized = id.trim().to_ascii_lowercase();
                if normalized.is_empty() || normalized == "general" {
                    GateDecision::allow()
                } else {
                    GateDecision::deny("unlock-reason-scenes")
                }
            }
            Feature::PaperStudio => GateDecision::deny("unlock-reason-paper"),
            Feature::ShareAndPresent => GateDecision::deny("unlock-reason-share"),
            Feature::ExportFormat(fmt) => {
                let normalized = fmt.trim().trim_start_matches('.').to_ascii_lowercase();
                if matches!(normalized.as_str(), "png" | "md" | "markdown") {
                    GateDecision::allow()
                } else {
                    GateDecision::deny("unlock-reason-export")
                }
            }
            Feature::RemoteModel => GateDecision::deny("unlock-reason-remote"),
        }
    }

    /// Apply a StoreKit 2 entitlement update (purchase, restore, or refund/revocation) and persist it.
    pub fn apply_storekit_entitlement(&mut self, unlocked: bool, tx_id: Option<String>) -> Result<()> {
        let path = Self::path()?;
        self.apply_storekit_entitlement_to(unlocked, tx_id, &path)
    }

    /// Apply a StoreKit 2 entitlement update and persist it to `path`.
    pub fn apply_storekit_entitlement_to(&mut self, unlocked: bool, tx_id: Option<String>, path: &Path) -> Result<()> {
        if unlocked {
            let keep_date = self.record.tier == Tier::Full
                && self.record.source == Some(UnlockSource::StoreKit)
                && self.record.transaction_id == tx_id
                && self.record.purchased_at.is_some();
            let purchased_at = if keep_date {
                self.record.purchased_at.clone()
            } else {
                Some(now_iso8601())
            };
            self.record = EntitlementRecord {
                tier: Tier::Full,
                source: Some(UnlockSource::StoreKit),
                transaction_id: tx_id,
                purchased_at,
                mac: String::new(),
            };
            self.simulate_starter = false;
            self.save_to(path)
        } else {
            // Do not wipe a desktop offline LicenseKey unlock when StoreKit reports no IAP transaction.
            if self.record.source == Some(UnlockSource::LicenseKey) && !Self::app_store_build() {
                return Ok(());
            }
            self.record = EntitlementRecord::starter();
            self.save_to(path)
        }
    }

    /// Verify and activate an offline desktop license key (`ALCYO-XXXX-XXXX-XXXX-XXXX`).
    pub fn activate_license_key(&mut self, key: &str) -> Result<()> {
        let path = Self::path()?;
        self.activate_license_key_to(key, &path)
    }

    /// Verify and activate an offline desktop license key, persisting to `path`.
    pub fn activate_license_key_to(&mut self, key: &str, path: &Path) -> Result<()> {
        let Some(canonical) = verify_license_key(key) else {
            bail!("invalid license key");
        };
        self.record = EntitlementRecord {
            tier: Tier::Full,
            source: Some(UnlockSource::LicenseKey),
            transaction_id: Some(canonical),
            purchased_at: Some(now_iso8601()),
            mac: String::new(),
        };
        self.simulate_starter = false;
        self.save_to(path)
    }
}

/// Normalize and verify an offline license key of shape `ALCYO-XXXX-XXXX-XXXX-XXXX`.
/// The final 4-character segment is a deterministic SHA-256 checksum over the first 3 segments.
pub fn verify_license_key(raw: &str) -> Option<String> {
    let cleaned = raw.trim().to_ascii_uppercase();
    let parts: Vec<&str> = cleaned.split('-').collect();
    if parts.len() != 5 || parts[0] != "ALCYO" {
        return None;
    }
    for seg in &parts[1..] {
        if seg.len() != 4 || !seg.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return None;
        }
    }
    let body = format!("{}{}{}", parts[1], parts[2], parts[3]);
    let expected = license_checksum(&body);
    if !constant_time_eq(parts[4].as_bytes(), expected.as_bytes()) {
        return None;
    }
    Some(cleaned)
}

/// Compute the 4-character deterministic checksum segment for a 12-character license body.
pub fn license_checksum(body: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(LICENSE_SALT.as_bytes());
    hasher.update(b":");
    hasher.update(body.trim().to_ascii_uppercase().as_bytes());
    let digest = hasher.finalize();
    let mut out = String::with_capacity(4);
    for i in 0..4 {
        let idx = (digest[i] as usize) % LICENSE_ALPHABET.len();
        out.push(LICENSE_ALPHABET[idx] as char);
    }
    out
}

/// Build a valid `ALCYO-XXXX-XXXX-XXXX-XXXX` key from 3 four-character alphanumeric groups (for tooling/tests).
pub fn format_license_key(g1: &str, g2: &str, g3: &str) -> Result<String> {
    let groups = [g1.trim().to_ascii_uppercase(), g2.trim().to_ascii_uppercase(), g3.trim().to_ascii_uppercase()];
    for g in &groups {
        if g.len() != 4 || !g.bytes().all(|b| b.is_ascii_alphanumeric()) {
            bail!("each license key group must be 4 ASCII alphanumeric characters");
        }
    }
    let body = format!("{}{}{}", groups[0], groups[1], groups[2]);
    let check = license_checksum(&body);
    Ok(format!("ALCYO-{}-{}-{}-{check}", groups[0], groups[1], groups[2]))
}

fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Format current UTC time as RFC 3339 (`YYYY-MM-DDTHH:MM:SSZ`) without extra dependencies.
fn now_iso8601() -> String {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let second = rem % 60;
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// Howard Hinnant's `civil_from_days`: convert days since 1970-01-01 to `(year, month, day)`.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = if m <= 2 { y + 1 } else { y };
    (year, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn temp_path(label: &str) -> PathBuf {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let id = SEQ.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!("alcyo-entitlement-{}-{}-{label}.json", std::process::id(), id))
    }

    #[test]
    fn all_seven_feature_gates_in_starter_and_full() {
        let mut state = EntitlementState {
            record: EntitlementRecord::starter(),
            simulate_starter: true, // forces enforcement even without ALCYO_PAYWALL=1
            tampered: false,
        };
        assert!(!state.is_full());
        assert!(state.enforcement_active());

        // 1. ExtraMeetings: 0 -> 1 allowed, 1 -> 2 blocked.
        assert!(state.check(Feature::ExtraMeetings { active_count: 0 }).allowed);
        let d = state.check(Feature::ExtraMeetings { active_count: 1 });
        assert!(!d.allowed && d.reason_key == "unlock-reason-meetings");
        assert!(!state.check(Feature::ExtraMeetings { active_count: 3 }).allowed);

        // 2. MeetingSearch: locked.
        let d = state.check(Feature::MeetingSearch);
        assert!(!d.allowed && d.reason_key == "unlock-reason-search");

        // 3. ScenePack: General / empty allowed, specialized packs locked.
        assert!(state.check(Feature::ScenePack("".into())).allowed);
        assert!(state.check(Feature::ScenePack("general".into())).allowed);
        assert!(state.check(Feature::ScenePack("GENERAL".into())).allowed);
        let d = state.check(Feature::ScenePack("edu".into()));
        assert!(!d.allowed && d.reason_key == "unlock-reason-scenes");
        assert!(!state.check(Feature::ScenePack("research".into())).allowed);

        // 4. PaperStudio: locked.
        let d = state.check(Feature::PaperStudio);
        assert!(!d.allowed && d.reason_key == "unlock-reason-paper");

        // 5. ShareAndPresent: locked.
        let d = state.check(Feature::ShareAndPresent);
        assert!(!d.allowed && d.reason_key == "unlock-reason-share");

        // 6. ExportFormat: PNG / MD / Markdown allowed case-insensitively, all others locked.
        for ok in ["png", "PNG", ".png", "md", "MD", "markdown", "Markdown"] {
            assert!(state.check(Feature::ExportFormat(ok.into())).allowed, "expected {ok} allowed");
        }
        for locked in ["svg", "pdf", "gif", "mp4", "webm", "html", "wav"] {
            let d = state.check(Feature::ExportFormat(locked.into()));
            assert!(!d.allowed && d.reason_key == "unlock-reason-export", "expected {locked} locked");
        }

        // 7. RemoteModel: locked.
        let d = state.check(Feature::RemoteModel);
        assert!(!d.allowed && d.reason_key == "unlock-reason-remote");

        // Full Unlock opens every single gate.
        state.record = EntitlementRecord {
            tier: Tier::Full,
            source: Some(UnlockSource::StoreKit),
            transaction_id: Some("tx-123".into()),
            purchased_at: Some("2026-12-31T00:00:00Z".into()),
            mac: String::new(),
        };
        state.record.reseal();
        state.simulate_starter = false;
        assert!(state.is_full());
        for feature in [
            Feature::ExtraMeetings { active_count: 42 },
            Feature::MeetingSearch,
            Feature::ScenePack("research".into()),
            Feature::PaperStudio,
            Feature::ShareAndPresent,
            Feature::ExportFormat("mp4".into()),
            Feature::RemoteModel,
        ] {
            assert!(state.check(feature.clone()).allowed, "expected {feature:?} allowed when full");
        }
    }

    #[test]
    fn purchase_persists_offline_reload_and_refund_reverts_to_starter() {
        let path = temp_path("purchase-refund");
        let _ = fs::remove_file(&path);

        let mut state = EntitlementState::load_from(&path);
        assert_eq!(state.record.tier, Tier::Starter);
        assert!(!state.tampered);

        // Purchase -> Full, persisted with valid MAC.
        state.apply_storekit_entitlement_to(true, Some("2000000123456".into()), &path).unwrap();
        assert_eq!(state.record.tier, Tier::Full);
        assert_eq!(state.record.source, Some(UnlockSource::StoreKit));
        assert!(state.record.purchased_at.is_some());

        // Offline reload preserves Full Unlock.
        let reloaded = EntitlementState::load_from(&path);
        assert_eq!(reloaded.record.tier, Tier::Full);
        assert_eq!(reloaded.record.source, Some(UnlockSource::StoreKit));
        assert_eq!(reloaded.record.transaction_id.as_deref(), Some("2000000123456"));
        assert!(!reloaded.tampered);
        assert!(reloaded.is_full());

        // Refund / revocation reverts cleanly to Starter.
        let mut after_refund = reloaded;
        after_refund.apply_storekit_entitlement_to(false, None, &path).unwrap();
        assert_eq!(after_refund.record.tier, Tier::Starter);
        assert_eq!(after_refund.record.source, None);
        assert_eq!(after_refund.record.transaction_id, None);
        let reloaded_starter = EntitlementState::load_from(&path);
        assert_eq!(reloaded_starter.record.tier, Tier::Starter);
        assert!(!reloaded_starter.tampered);

        let _ = fs::remove_file(&path);
    }

    #[test]
    fn tampered_entitlement_file_is_rejected_safely() {
        let path = temp_path("tampered");
        let mut state = EntitlementState::load_from(&path);
        state.apply_storekit_entitlement_to(true, Some("tx-ok".into()), &path).unwrap();

        // Attacker flips transaction_id or edits tier without recomputing MAC.
        let raw = fs::read_to_string(&path).unwrap();
        let forged = raw.replace("tx-ok", "tx-forged");
        fs::write(&path, forged).unwrap();
        let loaded = EntitlementState::load_from(&path);
        assert_eq!(loaded.record.tier, Tier::Starter);
        assert!(loaded.tampered);

        // Corrupt JSON also falls back cleanly.
        fs::write(&path, "{ not valid json").unwrap();
        let loaded_bad = EntitlementState::load_from(&path);
        assert_eq!(loaded_bad.record.tier, Tier::Starter);
        assert!(loaded_bad.tampered);

        let _ = fs::remove_file(&path);
    }

    #[test]
    fn offline_license_key_valid_and_invalid_and_not_clobbered_by_storekit() {
        let path = temp_path("license");
        let _ = fs::remove_file(&path);

        let key = format_license_key("AB12", "CD34", "EF56").unwrap();
        assert!(key.starts_with("ALCYO-AB12-CD34-EF56-"));
        assert_eq!(verify_license_key(&key), Some(key.clone()));
        assert_eq!(verify_license_key(&format!("  {}  ", key.to_ascii_lowercase())), Some(key.clone()));

        // Invalid checksum, wrong prefix, wrong shape.
        let mut bad = key.clone();
        bad.pop();
        bad.push(if key.ends_with('Z') { '2' } else { 'Z' });
        assert_eq!(verify_license_key(&bad), None);
        assert_eq!(verify_license_key("OTHER-AB12-CD34-EF56-AAAA"), None);
        assert_eq!(verify_license_key("ALCYO-AB12-CD34"), None);

        let mut state = EntitlementState::load_from(&path);
        assert!(state.activate_license_key_to(&bad, &path).is_err());
        assert_eq!(state.record.tier, Tier::Starter);

        state.activate_license_key_to(&key, &path).unwrap();
        assert_eq!(state.record.tier, Tier::Full);
        assert_eq!(state.record.source, Some(UnlockSource::LicenseKey));

        // On non-App-Store desktop builds, an empty StoreKit entitlement check must not wipe a valid LicenseKey.
        if !EntitlementState::app_store_build() {
            state.apply_storekit_entitlement_to(false, None, &path).unwrap();
            assert_eq!(state.record.tier, Tier::Full);
            assert_eq!(state.record.source, Some(UnlockSource::LicenseKey));
        }

        let reloaded = EntitlementState::load_from(&path);
        assert_eq!(reloaded.record.tier, Tier::Full);
        assert_eq!(reloaded.record.transaction_id.as_deref(), Some(key.as_str()));

        let _ = fs::remove_file(&path);
    }

    #[test]
    fn enforcement_inactive_allows_all_starter_features_until_paywall_enabled() {
        let state = EntitlementState {
            record: EntitlementRecord::starter(),
            simulate_starter: false,
            tampered: false,
        };
        if !state.enforcement_active() {
            assert!(state.check(Feature::PaperStudio).allowed);
            assert!(state.check(Feature::ExtraMeetings { active_count: 10 }).allowed);
        }
    }
}
