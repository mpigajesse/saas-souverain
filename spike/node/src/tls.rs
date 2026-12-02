//! Clients HTTPS vers les services de l'éditeur : portail et relais (S3).
//!
//! Décision du 2026-12-02 : le portail et le relais sont servis en HTTPS par un
//! proxy dont l'autorité de certification est **interne** (pas de nom de
//! domaine public). Le client `reqwest` du nœud (rustls, racines `webpki`)
//! ignore les autorités du système : la CA de l'éditeur lui est fournie, soit
//! par fichier (`AMANE_CA_FILE`), soit par la pile en base64
//! (`AMANE_CA_PEM_B64`, certificat public : pas de montage de fichier, qui
//! se heurterait aux droits du dossier d'installation sous Windows), et
//! ajoutée aux racines de confiance. Sans ces variables, rien ne change.

use anyhow::{Context, Result};

/// Fichier PEM de l'autorité de certification de l'éditeur.
pub const VARIABLE_CA: &str = "AMANE_CA_FILE";
/// Même certificat, en PEM encodé base64, posé par la pile (S3b).
pub const VARIABLE_CA_B64: &str = "AMANE_CA_PEM_B64";

/// Constructeur de client pour le portail et le relais. Si `AMANE_CA_FILE`
/// est défini, son contenu doit être lisible et contenir au moins un
/// certificat : sinon erreur, jamais de repli silencieux sans la CA.
pub fn client_builder() -> Result<reqwest::ClientBuilder> {
    let chemin = std::env::var(VARIABLE_CA).unwrap_or_default();
    if !chemin.trim().is_empty() {
        return builder_avec_ca(chemin.trim());
    }
    let b64 = std::env::var(VARIABLE_CA_B64).unwrap_or_default();
    builder_avec_ca_b64(b64.trim())
}

fn builder_avec_ca(chemin: &str) -> Result<reqwest::ClientBuilder> {
    if chemin.is_empty() {
        return Ok(reqwest::Client::builder());
    }
    let pem = std::fs::read(chemin).with_context(|| format!("{VARIABLE_CA} : lecture de {chemin}"))?;
    builder_avec_pem(&pem, &format!("{VARIABLE_CA} ({chemin})"))
}

fn builder_avec_ca_b64(b64: &str) -> Result<reqwest::ClientBuilder> {
    use base64::Engine as _;
    if b64.is_empty() {
        return Ok(reqwest::Client::builder());
    }
    let pem = base64::engine::general_purpose::STANDARD
        .decode(b64)
        .with_context(|| format!("{VARIABLE_CA_B64} : base64 invalide"))?;
    builder_avec_pem(&pem, VARIABLE_CA_B64)
}

fn builder_avec_pem(pem: &[u8], origine: &str) -> Result<reqwest::ClientBuilder> {
    let certificats = reqwest::Certificate::from_pem_bundle(pem)
        .with_context(|| format!("{origine} : PEM invalide"))?;
    if certificats.is_empty() {
        anyhow::bail!("{origine} : aucun certificat");
    }
    let mut builder = reqwest::Client::builder();
    for certificat in certificats {
        builder = builder.add_root_certificate(certificat);
    }
    Ok(builder)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn donnee(nom: &str) -> String {
        format!("{}/tests-donnees/{nom}", env!("CARGO_MANIFEST_DIR"))
    }

    #[test]
    fn sans_variable_le_client_se_construit() {
        assert!(builder_avec_ca("").unwrap().build().is_ok());
    }

    #[test]
    fn ca_valide_ajoutee() {
        assert!(builder_avec_ca(&donnee("ca-de-test.pem")).unwrap().build().is_ok());
    }

    /// Bout en bout contre un vrai serveur HTTPS dont la CA est interne :
    /// `AMANE_TEST_HTTPS_URL` (ex. le portail derrière Caddy) et
    /// `AMANE_TEST_CA_FILE` (la racine de Caddy). Avec la CA : accepté ;
    /// sans elle : refusé à la vérification du certificat.
    #[tokio::test]
    async fn https_avec_et_sans_la_ca_de_l_editeur() {
        let (Ok(url), Ok(ca)) = (std::env::var("AMANE_TEST_HTTPS_URL"), std::env::var("AMANE_TEST_CA_FILE")) else {
            eprintln!("AMANE_TEST_HTTPS_URL / AMANE_TEST_CA_FILE non définis — essai HTTPS ignoré");
            return;
        };
        let avec = builder_avec_ca(&ca).unwrap().build().unwrap();
        let r = avec.get(&url).send().await.expect("HTTPS refusé alors que la CA est fournie");
        assert!(r.status().as_u16() < 500, "réponse inattendue : {}", r.status());
        let sans = builder_avec_ca("").unwrap().build().unwrap();
        let e = sans.get(&url).send().await.expect_err("un certificat d'une CA inconnue doit être refusé");
        assert!(e.is_connect() || e.is_request(), "erreur inattendue : {e:?}");
    }

    #[test]
    fn ca_en_base64_ajoutee_ou_refusee() {
        use base64::Engine as _;
        let pem = std::fs::read(donnee("ca-de-test.pem")).unwrap();
        let b64 = base64::engine::general_purpose::STANDARD.encode(pem);
        assert!(builder_avec_ca_b64(&b64).unwrap().build().is_ok());
        assert!(builder_avec_ca_b64("").unwrap().build().is_ok(), "sans variable : inchangé");
        assert!(builder_avec_ca_b64("pas du base64 !").is_err());
        let pas_un_pem = base64::engine::general_purpose::STANDARD.encode("pas un certificat");
        assert!(builder_avec_ca_b64(&pas_un_pem).is_err());
    }

    #[test]
    fn ca_absente_ou_invalide_refusee() {
        assert!(builder_avec_ca(&donnee("n-existe-pas.pem")).is_err(), "fichier absent");
        let vide = std::env::temp_dir().join(format!("ca-vide-{}.pem", std::process::id()));
        std::fs::write(&vide, "pas un certificat\n").unwrap();
        assert!(builder_avec_ca(vide.to_str().unwrap()).is_err(), "aucun certificat");
        let _ = std::fs::remove_file(vide);
    }
}
