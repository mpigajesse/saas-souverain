//! Lecture seule de l'application hébergée quand la licence a expiré (D-02c).
//!
//! Décision du 2026-12-01 : à l'expiration, la PME garde l'accès à ses
//! données en lecture, et les nouvelles écritures sont bloquées jusqu'au
//! renouvellement. Le portail refuse alors l'annonce du nœud avec
//! `403 {"reason": "license_expired"}` ; le nœud primaire en déduit l'état et
//! fixe `default_transaction_read_only` sur le rôle de l'application, puis
//! ferme ses sessions pour qu'elles se rouvrent en lecture seule. Au
//! renouvellement, le réglage est retiré de la même façon.
//!
//! Limite : une application qui forcerait explicitement
//! `SET transaction_read_only = off` contournerait le blocage. Le mécanisme
//! ne modifie ni l'image de l'éditeur ni la propriété de sa base.

use anyhow::{Context, Result};
use sqlx::{Connection, PgConnection};

/// Rôle PostgreSQL de l'application hébergée (créé par l'orchestrateur).
pub const ROLE_APPLICATION: &str = "application";

/// État de la licence déduit de la réponse du portail à l'annonce.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EtatLicence {
    /// Annonce acceptée (2xx).
    Valide,
    /// Annonce refusée pour licence expirée (403 `license_expired`).
    Expiree,
    /// Portail injoignable ou autre refus : on ne change rien.
    Inconnu,
}

/// Déduit l'état de la licence du code HTTP et du corps de la réponse.
pub fn etat_depuis_reponse(status: u16, corps: &str) -> EtatLicence {
    if (200..300).contains(&status) {
        return EtatLicence::Valide;
    }
    if status == 403 {
        if let Ok(json) = serde_json::from_str::<serde_json::Value>(corps) {
            if json["reason"].as_str() == Some("license_expired") {
                return EtatLicence::Expiree;
            }
        }
    }
    EtatLicence::Inconnu
}

/// Le réglage de lecture seule est-il posé sur le rôle de l'application ?
const REQUETE_ETAT: &str = "SELECT EXISTS (
    SELECT 1 FROM pg_db_role_setting s JOIN pg_roles r ON r.oid = s.setrole
    WHERE r.rolname = $1 AND s.setdatabase = 0
      AND 'default_transaction_read_only=on' = ANY (s.setconfig))";

/// Met le rôle de l'application en lecture seule (`true`) ou le rétablit
/// (`false`), puis ferme ses sessions. Idempotent : sans changement à faire,
/// rien n'est écrit et aucune session n'est coupée. Renvoie `true` si l'état a
/// changé. Sans rôle `application` (pas d'application avec base), ne fait rien.
///
/// `pg_base_url` : connexion superutilisateur au primaire, sans base
/// (`postgres://u:p@h:port`, comme pour les sauvegardes).
pub async fn garantir_lecture_seule(pg_base_url: &str, lecture_seule: bool) -> Result<bool> {
    let url = format!("{}/postgres", pg_base_url.trim_end_matches('/'));
    let mut conn = PgConnection::connect(&url).await.context("connexion au primaire")?;

    let role_existe: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = $1)")
        .bind(ROLE_APPLICATION)
        .fetch_one(&mut conn)
        .await?;
    if !role_existe {
        return Ok(false);
    }
    let deja: bool = sqlx::query_scalar(REQUETE_ETAT).bind(ROLE_APPLICATION).fetch_one(&mut conn).await?;
    if deja == lecture_seule {
        return Ok(false);
    }
    // Nom de rôle constant : pas d'entrée extérieure dans ces requêtes.
    let reglage = if lecture_seule {
        format!("ALTER ROLE {ROLE_APPLICATION} SET default_transaction_read_only = on")
    } else {
        format!("ALTER ROLE {ROLE_APPLICATION} RESET default_transaction_read_only")
    };
    sqlx::query(&reglage).execute(&mut conn).await.context("réglage du rôle de l'application")?;
    // Les sessions ouvertes gardent l'ancien réglage : on les ferme pour que
    // l'application se reconnecte avec le nouveau.
    sqlx::query(
        "SELECT pg_terminate_backend(pid) FROM pg_stat_activity
         WHERE usename = $1 AND pid <> pg_backend_pid()",
    )
    .bind(ROLE_APPLICATION)
    .execute(&mut conn)
    .await
    .context("fermeture des sessions de l'application")?;
    conn.close().await.ok();
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn etat_de_la_licence_selon_la_reponse() {
        assert_eq!(etat_depuis_reponse(200, "{}"), EtatLicence::Valide);
        assert_eq!(etat_depuis_reponse(201, ""), EtatLicence::Valide);
        assert_eq!(
            etat_depuis_reponse(403, r#"{"status":"refused","reason":"license_expired"}"#),
            EtatLicence::Expiree
        );
        // Autres refus et pannes : aucun changement de mode.
        assert_eq!(etat_depuis_reponse(403, r#"{"reason":"no_license"}"#), EtatLicence::Inconnu);
        assert_eq!(etat_depuis_reponse(403, r#"{"reason":"licence_exceeded"}"#), EtatLicence::Inconnu);
        assert_eq!(etat_depuis_reponse(403, "pas du json"), EtatLicence::Inconnu);
        assert_eq!(etat_depuis_reponse(429, r#"{"reason":"license_expired"}"#), EtatLicence::Inconnu);
        assert_eq!(etat_depuis_reponse(500, ""), EtatLicence::Inconnu);
    }

    /// Intégration avec un vrai PostgreSQL : `AMANE_TEST_PG` = URL
    /// superutilisateur sans base (`postgres://postgres:mdp@hote:5432`).
    #[tokio::test]
    async fn lecture_seule_contre_postgresql() {
        let Ok(base) = std::env::var("AMANE_TEST_PG") else {
            eprintln!("AMANE_TEST_PG non défini — intégration PostgreSQL ignorée");
            return;
        };
        let admin_url = format!("{base}/postgres");
        let mut admin = PgConnection::connect(&admin_url).await.unwrap();
        for q in [
            "DROP DATABASE IF EXISTS application",
            "DROP ROLE IF EXISTS application",
            "CREATE ROLE application LOGIN PASSWORD 'mdp-application-test'",
            "CREATE DATABASE application OWNER application",
        ] {
            sqlx::query(q).execute(&mut admin).await.unwrap();
        }
        let hote = base.rsplit('@').next().unwrap();
        let url_app = format!("postgres://application:mdp-application-test@{hote}/application");
        let mut app = PgConnection::connect(&url_app).await.unwrap();
        sqlx::query("CREATE TABLE factures (n int)").execute(&mut app).await.unwrap();
        sqlx::query("INSERT INTO factures VALUES (1)").execute(&mut app).await.unwrap();

        // Expiration : passage en lecture seule, session ouverte coupée.
        assert!(garantir_lecture_seule(&base, true).await.unwrap(), "l'état doit changer");
        assert!(
            sqlx::query("SELECT 1").execute(&mut app).await.is_err(),
            "la session ouverte de l'application doit être fermée"
        );
        let mut app = PgConnection::connect(&url_app).await.unwrap();
        let lu: i64 = sqlx::query_scalar("SELECT count(*) FROM factures").fetch_one(&mut app).await.unwrap();
        assert_eq!(lu, 1, "les données restent lisibles");
        let ecriture = sqlx::query("INSERT INTO factures VALUES (2)").execute(&mut app).await;
        assert!(
            ecriture.as_ref().is_err_and(|e| e.to_string().contains("read-only")),
            "l'écriture doit être refusée : {ecriture:?}"
        );
        // Idempotent : rien à changer, la session de lecture n'est pas coupée.
        assert!(!garantir_lecture_seule(&base, true).await.unwrap());
        sqlx::query("SELECT 1").execute(&mut app).await.unwrap();

        // Renouvellement : écritures rétablies.
        assert!(garantir_lecture_seule(&base, false).await.unwrap());
        let mut app = PgConnection::connect(&url_app).await.unwrap();
        sqlx::query("INSERT INTO factures VALUES (3)").execute(&mut app).await.unwrap();
        assert!(!garantir_lecture_seule(&base, false).await.unwrap());
        drop(app);

        sqlx::query("SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE usename = 'application'")
            .execute(&mut admin)
            .await
            .unwrap();
        sqlx::query("DROP DATABASE application").execute(&mut admin).await.unwrap();
        sqlx::query("DROP ROLE application").execute(&mut admin).await.unwrap();
    }
}
