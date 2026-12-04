use std::path::Path;

use anyhow::{anyhow, Context, Result};
use sqlx::PgPool;
use time::OffsetDateTime;

use crate::autorite;
use crate::cmd::run::ouvrir_dek;
use crate::config::NodeConfig;
use crate::sauvegarde::cible_depuis_env;

/// `ss-node autorite [--recreer]` : autorité HTTPS de la PME (S3d).
///
/// Opération humaine : le nœud ne remplace jamais de lui-même une autorité
/// qu'il ne sait pas ouvrir (DEK récupérée, sauvegarde antérieure à l'autorité).
pub async fn run(recreer: bool, config_path: &Path) -> Result<()> {
    let mut config = NodeConfig::load(config_path)?;
    config.apply_env_overrides();
    let dek = ouvrir_dek(&config)?.ok_or_else(|| anyhow!("DEK absente : enrôlez d'abord cette machine (ss-node enroler)"))?;
    // `docker exec` n'a pas le PG_URL composé par le point d'entrée : même
    // connexion que `sauvegarder` et `restaurer`.
    let cible = cible_depuis_env(&config.relay_url, config.tenant_id)?;
    let pool = PgPool::connect(&format!("{}/amane", cible.pg_base_url)).await.context("connexion PostgreSQL")?;

    let scellee = if recreer {
        let neuve = autorite::remplacer(&pool, &dek, config.tenant_name.as_deref().unwrap_or("PME")).await?;
        println!("Autorité remplacée. Les serveurs l'adoptent en une minute ; chaque poste doit importer la nouvelle.");
        neuve
    } else {
        autorite::lire(&pool).await?.ok_or_else(|| anyhow!("la PME n'a pas encore d'autorité : le nœud la crée au démarrage"))?
    };
    println!("Empreinte SHA-256 : {}", scellee.empreinte());
    let noms = autorite::noms_du_serveur("127.0.0.1", "");
    match scellee.certifier(&dek, &noms, OffsetDateTime::now_utc()) {
        Ok(_) => println!("Utilisable par cette machine : oui"),
        Err(e) => println!(
            "Utilisable par cette machine : NON — {e:#}\n\
             Après une récupération, restaurez d'abord la base : ss-node restaurer --base amane --jour <1..7>.\n\
             Si elle reste inutilisable : ss-node autorite --recreer."
        ),
    }
    Ok(())
}
