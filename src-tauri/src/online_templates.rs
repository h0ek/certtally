use certtally_core::templates::{valid_template_id, TemplateData, TemplatePack, MAX_PACK_BYTES};
use ring::signature::{UnparsedPublicKey, ED25519};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::Manager;

const BASE: &str = "https://raw.githubusercontent.com/h0ek/certtally/main/templates/catalog/";
const MAX_INDEX_BYTES: usize = 1024 * 1024;
const MAX_ENTRIES: usize = 2000;
const PUBLIC_KEY: &str = include_str!("../../templates/trust/catalog-public-key.hex");
const SIGNING_CONTEXT: &[u8] = b"CertTally catalogue index v2\0";

fn decode_hex<const N: usize>(value: &str) -> Result<[u8; N], String> {
    let value = value.trim();
    if value.len() != N * 2
        || !value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err("Invalid catalogue signing material.".into());
    }
    let mut result = [0; N];
    hex::decode_to_slice(value, &mut result)
        .map_err(|_| "Invalid catalogue signing material.".to_owned())?;
    Ok(result)
}

fn pinned_key() -> Result<[u8; 32], String> {
    if PUBLIC_KEY.trim() == "UNCONFIGURED" {
        return Err("Online catalogue signing is not configured in this build. Use bundled or local templates.".into());
    }
    decode_hex(PUBLIC_KEY)
}

fn verify_index_signature(key: &[u8; 32], bytes: &[u8], signature: &[u8]) -> Result<(), String> {
    if bytes.len() > MAX_INDEX_BYTES || signature.len() > 130 {
        return Err("Catalogue signature or index exceeds size limit.".into());
    }
    let signature = std::str::from_utf8(signature)
        .map_err(|_| "Invalid catalogue signature encoding.".to_owned())?;
    let signature = decode_hex::<64>(signature)?;
    let mut message = Vec::with_capacity(SIGNING_CONTEXT.len() + bytes.len());
    message.extend_from_slice(SIGNING_CONTEXT);
    message.extend_from_slice(bytes);
    UnparsedPublicKey::new(&ED25519, key)
        .verify(&message, &signature)
        .map_err(|_| "Catalogue signature verification failed. Nothing was imported.".into())
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Certification,
    Activity,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogEntry {
    id: String,
    revision: u32,
    title: String,
    provider: Option<String>,
    kind: Kind,
    sha256: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CatalogIndex {
    schema_version: u32,
    generation: u32,
    issued_at: i64,
    expires_at: i64,
    entries: Vec<CatalogEntry>,
}

fn valid_text(value: &str) -> bool {
    !value.trim().is_empty() && value.chars().count() <= 120 && !value.chars().any(char::is_control)
}

fn valid_hash(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn parse_index(bytes: &[u8]) -> Result<CatalogIndex, String> {
    if bytes.len() > MAX_INDEX_BYTES {
        return Err("Online catalogue index exceeds size limit.".into());
    }
    let index: CatalogIndex =
        serde_json::from_slice(bytes).map_err(|_| "Invalid online catalogue index.".to_owned())?;
    if index.schema_version != 2
        || index.entries.len() > MAX_ENTRIES
        || index.generation == 0
        || index.issued_at < 1
        || index.expires_at <= index.issued_at
        || index.expires_at - index.issued_at > 90 * 86400
    {
        return Err("Unsupported online catalogue schema or size.".into());
    }
    let mut seen = HashSet::new();
    for entry in &index.entries {
        if !valid_template_id(&entry.id)
            || entry.id.starts_with("custom.")
            || entry.revision == 0
            || !valid_text(&entry.title)
            || !entry.provider.as_deref().is_none_or(valid_text)
            || !valid_hash(&entry.sha256)
            || !seen.insert((&entry.id, entry.revision))
        {
            return Err("Invalid or duplicate online catalogue entry.".into());
        }
    }
    Ok(index)
}

fn check_freshness(index: &CatalogIndex, now: i64) -> Result<(), String> {
    if index.issued_at > now.saturating_add(300) || index.expires_at <= now {
        return Err("Online catalogue expired or not yet valid. Check your system clock or use local templates.".into());
    }
    Ok(())
}

async fn remember_verified(
    app: &tauri::AppHandle,
    index: &CatalogIndex,
    digest: String,
) -> Result<(), String> {
    let root = app
        .path()
        .app_data_dir()
        .map_err(|_| "Catalogue trust path unavailable.".to_owned())?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "Invalid system clock.".to_owned())?
        .as_secs();
    check_freshness(
        index,
        i64::try_from(now).map_err(|_| "Invalid system clock.".to_owned())?,
    )?;
    let bundled = include_bytes!("../../templates/catalog/index.json");
    let baseline = parse_index(bundled)?.generation;
    let baseline_digest = hex::encode(Sha256::digest(bundled));
    let generation = index.generation;
    tauri::async_runtime::spawn_blocking(move || {
        certtally_storage::catalogue_trust::remember_index(
            &root,
            generation,
            &digest,
            baseline,
            &baseline_digest,
        )
    })
    .await
    .map_err(|_| "Catalogue trust worker failed.".to_owned())?
}

fn verify_pack(entry: &CatalogEntry, bytes: &[u8]) -> Result<TemplatePack, String> {
    if bytes.len() > MAX_PACK_BYTES || hex::encode(Sha256::digest(bytes)) != entry.sha256 {
        return Err("Template integrity check failed. Refresh the catalogue and try again.".into());
    }
    let pack = TemplatePack::from_json(bytes).map_err(|e| e.to_string())?;
    let [template] = pack.templates.as_slice() else {
        return Err("Online entry must contain exactly one template.".into());
    };
    let kind = match &template.data {
        TemplateData::Certification { .. } => Kind::Certification,
        TemplateData::Activity { .. } => Kind::Activity,
    };
    if template.id != entry.id
        || template.revision != entry.revision
        || template.title != entry.title
        || template.provider != entry.provider
        || kind != entry.kind
    {
        return Err("Template metadata does not match the online catalogue.".into());
    }
    Ok(pack)
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!("CertTally/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|_| "Could not initialize the online catalogue connection.".into())
}

async fn fetch(client: &reqwest::Client, name: &str, limit: usize) -> Result<Vec<u8>, String> {
    let unavailable =
        || "Online catalogue unavailable. Try again later or use bundled templates.".to_owned();
    let mut response = client
        .get(format!("{BASE}{name}"))
        .send()
        .await
        .map_err(|_| unavailable())?;
    if !response.status().is_success() {
        return Err(unavailable());
    }
    if response
        .content_length()
        .is_some_and(|size| size > limit as u64)
    {
        return Err("Online catalogue response exceeds size limit.".into());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| unavailable())? {
        if chunk.len() > limit.saturating_sub(bytes.len()) {
            return Err("Online catalogue response exceeds size limit.".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

async fn verified_catalogue(
    app: &tauri::AppHandle,
    client: &reqwest::Client,
    key: &[u8; 32],
) -> Result<(CatalogIndex, String), String> {
    let bytes = fetch(client, "index.json", MAX_INDEX_BYTES).await?;
    let signature = fetch(client, "index.sig", 130).await?;
    verify_index_signature(key, &bytes, &signature)?;
    let index = parse_index(&bytes)?;
    let digest = hex::encode(Sha256::digest(&bytes));
    remember_verified(app, &index, digest.clone()).await?;
    Ok((index, digest))
}

#[tauri::command]
pub async fn online_template_list(app: tauri::AppHandle) -> Result<Vec<CatalogEntry>, String> {
    let key = pinned_key()?;
    let client = client()?;
    Ok(verified_catalogue(&app, &client, &key).await?.0.entries)
}

#[tauri::command]
pub async fn online_template_preview(
    app: tauri::AppHandle,
    entry: CatalogEntry,
) -> Result<TemplatePack, String> {
    if !valid_template_id(&entry.id) || !valid_hash(&entry.sha256) || entry.revision == 0 {
        return Err("Invalid online catalogue selection.".into());
    }
    let key = pinned_key()?;
    let client = client()?;
    let (index, digest) = verified_catalogue(&app, &client, &key).await?;
    if !index.entries.contains(&entry) {
        return Err("The online catalogue changed. Refresh it before importing.".into());
    }
    let bytes = fetch(&client, &format!("{}.json", entry.sha256), MAX_PACK_BYTES).await?;
    let pack = verify_pack(&entry, &bytes)?;
    remember_verified(&app, &index, digest).await?;
    Ok(pack)
}

#[tauri::command]
pub fn bundled_template_pack() -> Result<TemplatePack, String> {
    let mut pack = TemplatePack::from_json(include_bytes!(
        "../../templates/certifications/provider-starter-pack.json"
    ))
    .map_err(|e| e.to_string())?;
    let additional = TemplatePack::from_json(include_bytes!(
        "../../templates/certifications/microsoft-fundamentals.json"
    ))
    .map_err(|e| e.to_string())?;
    pack.templates.extend(additional.templates);
    pack.validate().map_err(|e| e.to_string())?;
    Ok(pack)
}

#[cfg(test)]
mod tests {
    use super::*;

    const INDEX: &[u8] = include_bytes!("../../templates/catalog/index.json");

    fn fixture() -> (CatalogEntry, Vec<u8>) {
        let entry = parse_index(INDEX).unwrap().entries.remove(0);
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../templates/catalog")
            .join(format!("{}.json", entry.sha256));
        (entry, std::fs::read(path).unwrap())
    }

    #[test]
    fn validates_all_published_entries() {
        let entries = parse_index(INDEX).unwrap().entries;
        assert!(!entries.is_empty());
        for entry in entries {
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../templates/catalog")
                .join(format!("{}.json", entry.sha256));
            verify_pack(&entry, &std::fs::read(path).unwrap()).unwrap();
        }
        bundled_template_pack().unwrap();
    }

    #[test]
    fn rejects_tampering_and_metadata_mismatch() {
        let (mut entry, mut bytes) = fixture();
        bytes.push(b' ');
        assert!(verify_pack(&entry, &bytes).is_err());
        entry.sha256 = hex::encode(Sha256::digest(&bytes));
        entry.revision += 1;
        assert!(verify_pack(&entry, &bytes).is_err());
    }

    #[test]
    fn signed_index_rejects_modified_bytes_and_wrong_keys() {
        use ring::rand::SystemRandom;
        use ring::signature::{Ed25519KeyPair, KeyPair};
        let rng = SystemRandom::new();
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
        let pair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
        let key: [u8; 32] = pair.public_key().as_ref().try_into().unwrap();
        let message = [SIGNING_CONTEXT, INDEX].concat();
        let signature = hex::encode(pair.sign(&message).as_ref());
        assert!(verify_index_signature(&key, INDEX, signature.as_bytes()).is_ok());
        let mut modified = INDEX.to_vec();
        modified.push(b' ');
        assert!(verify_index_signature(&key, &modified, signature.as_bytes()).is_err());
        let mut wrong_key = key;
        wrong_key[0] ^= 1;
        assert!(verify_index_signature(&wrong_key, INDEX, signature.as_bytes()).is_err());
        assert!(verify_index_signature(&key, INDEX, b"invalid").is_err());
        assert!(verify_index_signature(&key, INDEX, &[b'0'; 131]).is_err());
        assert!(decode_hex::<32>("UNCONFIGURED").is_err());
    }

    #[test]
    fn verifies_node_generated_signature_vector() {
        let vector: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/catalogue-signature-vector.json"))
                .unwrap();
        let key = decode_hex::<32>(vector["public_key"].as_str().unwrap()).unwrap();
        let index = vector["index"].as_str().unwrap().as_bytes();
        let signature = vector["signature"].as_str().unwrap().as_bytes();
        verify_index_signature(&key, index, signature).unwrap();
        assert!(parse_index(index).unwrap().entries.is_empty());
    }

    #[test]
    fn signed_metadata_expires_and_rejects_future_release() {
        let index = parse_index(INDEX).unwrap();
        assert!(check_freshness(&index, index.issued_at - 301).is_err());
        assert!(check_freshness(&index, index.issued_at).is_ok());
        assert!(check_freshness(&index, index.expires_at - 1).is_ok());
        assert!(check_freshness(&index, index.expires_at).is_err());
    }

    #[test]
    fn rejects_bad_indices() {
        let mut index: serde_json::Value = serde_json::from_slice(INDEX).unwrap();
        let entry = index["entries"][0].clone();
        index["entries"].as_array_mut().unwrap().push(entry);
        assert!(parse_index(&serde_json::to_vec(&index).unwrap()).is_err());
        let mut index: serde_json::Value = serde_json::from_slice(INDEX).unwrap();
        index["entries"][0]["sha256"] = serde_json::json!("../index.json");
        assert!(parse_index(&serde_json::to_vec(&index).unwrap()).is_err());
        assert!(parse_index(br#"{"schema_version":1,"entries":[]}"#).is_err());
        assert!(parse_index(&vec![b' '; MAX_INDEX_BYTES + 1]).is_err());
    }
}
