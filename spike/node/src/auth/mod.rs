use anyhow::Result;
use argon2::password_hash::{rand_core::OsRng, SaltString};
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier};
use chrono::{DateTime, Utc};
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::Instant;
use sqlx::PgPool;
use uuid::Uuid;

use crate::ecoute::Canal;

pub mod routes;

// ── Shared application state ──────────────────────────────────────────────────

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub tenant_name: String,
    pub ports: crate::web::Ports,
    /// DEK du cluster, si cette machine la détient (enrôlement, étape 4).
    pub dek: Option<std::sync::Arc<ss_crypto::Dek>>,
    /// Codes d'enrôlement émis par ce nœud.
    pub invitations: std::sync::Arc<crate::enrolement::Invitations>,
    /// Échecs d'enrôlement par adresse IP, fenêtre glissante de 1 minute
    /// (protection contre le DoS par force brute sur `/api/enrolement`).
    pub echecs_enrolement_par_ip: Arc<Mutex<HashMap<IpAddr, (Instant, u32)>>>,
    /// Relais où déposer le blob de récupération (étape 8, ADR-010).
    pub relais: Option<crate::recuperation::Relais>,
    /// HTTPS de ce serveur et réglage « HTTPS seul » du cluster (S3d).
    pub https: Arc<crate::ecoute::Https>,
}

impl AppState {
    pub fn nouveau(
        pool: PgPool,
        tenant_name: String,
        ports: crate::web::Ports,
        dek: Option<Arc<ss_crypto::Dek>>,
        relais: Option<crate::recuperation::Relais>,
        https: Arc<crate::ecoute::Https>,
    ) -> Self {
        Self {
            pool,
            tenant_name,
            ports,
            dek,
            invitations: Arc::default(),
            echecs_enrolement_par_ip: Arc::default(),
            relais,
            https,
        }
    }
}

// ── User model ────────────────────────────────────────────────────────────────

#[derive(Clone, Debug, sqlx::FromRow)]
pub struct User {
    pub id: Uuid,
    pub username: String,
    pub full_name: String,
    pub role: String,
    pub password_hash: String,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
}

// ── Cluster info ──────────────────────────────────────────────────────────────

pub struct ClusterInfo {
    pub is_primary: bool,
    pub standbys: Vec<StandbyInfo>,
    pub primary_host: Option<String>,
    pub replication_lag: Option<String>,
}

pub struct StandbyInfo {
    pub name: String,
    pub state: String,
    pub client_addr: Option<String>,
}

pub async fn get_cluster_info(pool: &PgPool) -> ClusterInfo {
    let is_primary = sqlx::query_scalar::<_, bool>("SELECT NOT pg_is_in_recovery()")
        .fetch_one(pool)
        .await
        .unwrap_or(false);

    if is_primary {
        let standbys = sqlx::query_as::<_, (String, String, Option<String>)>(
            "SELECT application_name, state, client_addr::text
             FROM pg_stat_replication ORDER BY client_addr",
        )
        .fetch_all(pool)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|(name, state, client_addr)| StandbyInfo { name, state, client_addr })
        .collect();

        ClusterInfo {
            is_primary: true,
            standbys,
            primary_host: None,
            replication_lag: None,
        }
    } else {
        let row = sqlx::query_as::<_, (Option<String>, Option<String>)>(
            "SELECT sender_host, status FROM pg_stat_wal_receiver LIMIT 1",
        )
        .fetch_optional(pool)
        .await
        .unwrap_or(None);

        let (primary_host, replication_lag) = match row {
            Some((host, status)) => (host, status),
            None => (None, None),
        };

        ClusterInfo {
            is_primary: false,
            standbys: vec![],
            primary_host,
            replication_lag,
        }
    }
}

// ── Axum extractors ───────────────────────────────────────────────────────────

// ── Migrations ────────────────────────────────────────────────────────────────

pub async fn run_migrations(pool: &PgPool) -> Result<()> {
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS users (
            id            UUID         PRIMARY KEY DEFAULT gen_random_uuid(),
            username      VARCHAR(100) NOT NULL UNIQUE,
            full_name     VARCHAR(200) NOT NULL DEFAULT '',
            role          VARCHAR(20)  NOT NULL DEFAULT 'employee'
                          CHECK (role IN ('admin','employee')),
            password_hash TEXT         NOT NULL,
            is_active     BOOLEAN      NOT NULL DEFAULT TRUE,
            created_at    TIMESTAMPTZ  NOT NULL DEFAULT NOW()
        )",
    )
    .execute(pool)
    .await?;

    sqlx::query(
        "CREATE TABLE IF NOT EXISTS sessions (
            id         UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
            user_id    UUID        NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            expires_at TIMESTAMPTZ NOT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
        )",
    )
    .execute(pool)
    .await?;

    // Session ouverte en HTTPS ? Une session vue en clair ne vaut rien en HTTPS.
    sqlx::query("ALTER TABLE sessions ADD COLUMN IF NOT EXISTS chiffree BOOLEAN NOT NULL DEFAULT FALSE")
        .execute(pool)
        .await?;

    sqlx::query(
        "CREATE INDEX IF NOT EXISTS sessions_expires_at_idx ON sessions (expires_at)",
    )
    .execute(pool)
    .await?;

    Ok(())
}

// ── Bootstrap admin ───────────────────────────────────────────────────────────

pub async fn ensure_default_admin(pool: &PgPool) -> Result<()> {
    let (count,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM users WHERE role = 'admin'")
            .fetch_one(pool)
            .await?;

    if count > 0 {
        return Ok(());
    }

    use rand::distributions::Alphanumeric;
    use rand::Rng;
    let password: String = rand::thread_rng()
        .sample_iter(&Alphanumeric)
        .take(14)
        .map(char::from)
        .collect();

    let hash = hash_password(&password)?;
    sqlx::query(
        "INSERT INTO users (username, full_name, role, password_hash)
         VALUES ($1, $2, $3, $4)",
    )
    .bind("admin")
    .bind("Administrateur PME")
    .bind("admin")
    .bind(&hash)
    .execute(pool)
    .await?;

    println!("╔═══════════════════════════════════════════════╗");
    println!("║   PREMIER DÉMARRAGE — Compte administrateur   ║");
    println!("║                                               ║");
    println!("║   Identifiant : admin                         ║");
    println!("║   Mot de passe: {:<14}                ║", password);
    println!("║                                               ║");
    println!("║   → Changez-le dès la première connexion !   ║");
    println!("╚═══════════════════════════════════════════════╝");

    Ok(())
}

// ── Password ──────────────────────────────────────────────────────────────────

pub fn hash_password(password: &str) -> Result<String> {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| anyhow::anyhow!("Erreur hachage : {}", e))
}

pub fn verify_password(password: &str, hash: &str) -> bool {
    PasswordHash::new(hash)
        .ok()
        .map(|h| {
            Argon2::default()
                .verify_password(password.as_bytes(), &h)
                .is_ok()
        })
        .unwrap_or(false)
}

// ── Session helpers ───────────────────────────────────────────────────────────

pub async fn authenticate(pool: &PgPool, username: &str, password: &str) -> Option<User> {
    let user: Option<User> = sqlx::query_as::<_, User>(
        "SELECT id, username, full_name, role, password_hash, is_active, created_at
         FROM users WHERE username = $1 AND is_active = TRUE",
    )
    .bind(username)
    .fetch_optional(pool)
    .await
    .ok()
    .flatten();

    user.filter(|u| verify_password(password, &u.password_hash))
}

pub async fn create_session(pool: &PgPool, user_id: Uuid, canal: Canal) -> Result<Uuid> {
    let (id,): (Uuid,) = sqlx::query_as(
        "INSERT INTO sessions (user_id, expires_at, chiffree)
         VALUES ($1, NOW() + INTERVAL '8 hours', $2)
         RETURNING id",
    )
    .bind(user_id)
    .bind(canal.chiffre())
    .fetch_one(pool)
    .await?;
    Ok(id)
}

/// Utilisateur d'une session, si elle a été ouverte par ce même canal.
pub async fn get_session_user(pool: &PgPool, session_id: Uuid, canal: Canal) -> Option<User> {
    sqlx::query_as::<_, User>(
        "SELECT u.id, u.username, u.full_name, u.role, u.password_hash,
                u.is_active, u.created_at
         FROM sessions s
         JOIN users u ON u.id = s.user_id
         WHERE s.id = $1
           AND s.expires_at > NOW()
           AND s.chiffree = $2
           AND u.is_active = TRUE",
    )
    .bind(session_id)
    .bind(canal.chiffre())
    .fetch_optional(pool)
    .await
    .ok()
    .flatten()
}

pub async fn delete_session(pool: &PgPool, session_id: Uuid) -> Result<()> {
    sqlx::query("DELETE FROM sessions WHERE id = $1")
        .bind(session_id)
        .execute(pool)
        .await?;
    Ok(())
}

// ── User management ───────────────────────────────────────────────────────────

pub async fn create_user(
    pool: &PgPool,
    username: &str,
    full_name: &str,
    role: &str,
    password: &str,
) -> Result<Uuid> {
    let hash = hash_password(password)?;
    let (id,): (Uuid,) = sqlx::query_as(
        "INSERT INTO users (username, full_name, role, password_hash)
         VALUES ($1, $2, $3, $4) RETURNING id",
    )
    .bind(username.trim())
    .bind(full_name.trim())
    .bind(role)
    .bind(&hash)
    .fetch_one(pool)
    .await?;
    Ok(id)
}

pub async fn list_users(pool: &PgPool) -> Result<Vec<User>> {
    Ok(sqlx::query_as::<_, User>(
        "SELECT id, username, full_name, role, password_hash, is_active, created_at
         FROM users ORDER BY role DESC, username",
    )
    .fetch_all(pool)
    .await?)
}

pub async fn toggle_user(pool: &PgPool, id: Uuid) -> Result<()> {
    sqlx::query(
        "UPDATE users SET is_active = NOT is_active WHERE id = $1 AND role != 'admin'",
    )
    .bind(id)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn update_password(pool: &PgPool, id: Uuid, new_password: &str) -> Result<()> {
    let hash = hash_password(new_password)?;
    sqlx::query("UPDATE users SET password_hash = $1 WHERE id = $2")
        .bind(&hash)
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

// ── Cookie helpers ────────────────────────────────────────────────────────────

/// Cookie de session en HTTP. Deux noms, car un navigateur refuse qu'une page en
/// clair remplace un cookie réservé au HTTPS.
pub const COOKIE_CLAIR: &str = "ss_session";
/// Cookie de session en HTTPS : avec ce préfixe, le navigateur exige `Secure`.
pub const COOKIE_CHIFFRE: &str = "__Secure-ss_session";

pub fn nom_cookie(canal: Canal) -> &'static str {
    match canal {
        Canal::Clair => COOKIE_CLAIR,
        Canal::Chiffre => COOKIE_CHIFFRE,
    }
}

/// Réservé à la console (`Path=/amane`) : la racine du port appartient à
/// l'application hébergée.
fn cookie_session(canal: Canal, valeur: &str, duree: u32) -> String {
    let secure = if canal.chiffre() { "; Secure" } else { "" };
    format!("{}={valeur}; Path=/amane; HttpOnly; SameSite=Strict; Max-Age={duree}{secure}", nom_cookie(canal))
}

pub fn session_cookie_set(session_id: Uuid, canal: Canal) -> String {
    cookie_session(canal, &session_id.to_string(), 28800)
}

pub fn session_cookie_clear(canal: Canal) -> String {
    cookie_session(canal, "", 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cookie_selon_le_canal() {
        let id = Uuid::nil();
        let https = session_cookie_set(id, Canal::Chiffre);
        assert!(https.starts_with("__Secure-ss_session=") && https.contains("; Secure"));
        let http = session_cookie_set(id, Canal::Clair);
        assert!(http.starts_with("ss_session=") && !http.contains("Secure"));
        for c in [https, http, session_cookie_clear(Canal::Chiffre)] {
            assert!(c.contains("; Path=/amane;") && c.contains("HttpOnly") && c.contains("SameSite=Strict"), "{c}");
        }
    }
}
