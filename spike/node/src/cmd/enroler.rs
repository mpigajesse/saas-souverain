use std::path::Path;

use anyhow::{anyhow, bail, Context, Result};
use ss_crypto::DeviceKeyPair;

use crate::config::NodeConfig;
use crate::enrolement::{Demande, Reponse};

/// Taille maximale acceptée pour le certificat de l'autorité.
const CERTIFICAT_MAX: usize = 16 * 1024;

/// Demande la DEK au serveur `depuis`, après avoir vérifié qu'il s'agit bien
/// d'un serveur de la PME.
///
/// Le certificat de l'autorité est public : il est pris sans vérification, puis
/// comparé à l'empreinte que l'administrateur a lue dans la console. Seul un
/// serveur certifié par cette autorité reçoit ensuite le code.
pub async fn demander(depuis: &str, empreinte: &str, code: &str, cle_publique: &str) -> Result<Reponse> {
    let depuis = depuis.trim().trim_end_matches('/');
    if !depuis.starts_with("https://") {
        bail!("adresse attendue en https:// — le code d'enrôlement ne circule pas en clair");
    }
    let delai = std::time::Duration::from_secs(20);
    let certificat = reqwest::Client::builder()
        .danger_accept_invalid_certs(true) // vérifié juste après, par l'empreinte
        .redirect(reqwest::redirect::Policy::none())
        .timeout(delai)
        .build()?
        .get(format!("{depuis}{}", crate::ecoute::CHEMIN_AUTORITE))
        .send()
        .await
        .with_context(|| format!("serveur {depuis} injoignable"))?
        .error_for_status()
        .context("ce serveur ne donne pas l'autorité de la PME (est-il enrôlé ?)")?
        .bytes()
        .await?;
    if certificat.len() > CERTIFICAT_MAX || !crate::autorite::empreinte_correspond(&certificat, empreinte) {
        bail!(
            "empreinte différente de celle saisie : ce serveur n'est pas reconnu, le code n'a pas été envoyé. \
             Recopiez la commande affichée par la console ; si l'écart persiste, quelqu'un intercepte la connexion."
        );
    }

    let reponse = reqwest::Client::builder()
        .tls_built_in_root_certs(false)
        .add_root_certificate(reqwest::Certificate::from_der(&certificat).context("certificat illisible")?)
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(delai)
        .build()?
        .post(format!("{depuis}/amane/api/enrolement"))
        .json(&Demande { code: code.to_string(), cle_publique: cle_publique.to_string() })
        .send()
        .await
        .with_context(|| format!("connexion chiffrée avec {depuis} impossible"))?;
    if !reponse.status().is_success() {
        bail!("enrôlement refusé : {} {}", reponse.status(), reponse.text().await.unwrap_or_default());
    }
    reponse.json().await.context("réponse illisible")
}

/// `ss-node enroler --depuis <url> --empreinte <sha256> --code <code>` : reçoit
/// la DEK du cluster, scellée pour la clé publique de cette machine (étape 4,
/// ADR-008 ; empreinte et HTTPS : S3d, ADR-014).
pub async fn run(depuis: &str, empreinte: &str, code: &str, config_path: &Path) -> Result<()> {
    let mut config = NodeConfig::load(config_path)?;
    if config.sealed_dek_hex.is_some() {
        println!("Cette machine détient déjà la DEK : rien à faire.");
        return Ok(());
    }
    let secret: [u8; 32] = hex::decode(&config.secret_key_hex)
        .context("clé secrète illisible")?
        .try_into()
        .map_err(|_| anyhow!("clé secrète de taille inattendue"))?;
    let paire = DeviceKeyPair::from_secret_bytes(secret);
    let cle_publique = hex::encode(paire.public.as_bytes());
    let Reponse { dek_scellee } = demander(depuis, empreinte, code, &cle_publique).await?;
    // Vérification locale avant d'enregistrer : la DEK doit s'ouvrir avec la
    // clé privée de cette machine.
    paire
        .open_sealed_dek(&hex::decode(&dek_scellee).context("DEK scellée illisible")?)
        .map_err(|_| anyhow!("la DEK reçue ne s'ouvre pas avec la clé de cette machine"))?;
    config.sealed_dek_hex = Some(dek_scellee);
    config.save(config_path)?;
    println!("DEK du cluster reçue et enregistrée. Redémarrez le nœud : docker restart ss-node");
    Ok(())
}
