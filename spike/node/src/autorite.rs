//! Autorité de certification propre à la PME (S3d) : elle signe le certificat
//! HTTPS de chaque serveur du cluster.
//!
//! - Créée une fois par un serveur qui détient la DEK. Sa clé privée est
//!   chiffrée par la DEK et rangée dans la base `amane`, répliquée et
//!   sauvegardée : tout serveur enrôlé peut l'ouvrir, ni l'éditeur ni le relais.
//! - Le chiffrement est lié à l'empreinte du certificat : remplacer l'un sans
//!   l'autre dans la base est détecté.
//! - Elle est importée sur les postes des employés. Elle est donc limitée
//!   (contrainte de noms critique) aux adresses privées et aux noms locaux :
//!   volée, elle ne permet pas d'imiter un site public.
//! - Le certificat d'un serveur et sa clé ne vivent qu'en mémoire : il en crée
//!   de nouveaux à chaque démarrage, puis avant l'échéance.

use std::net::IpAddr;
use std::sync::Arc;

use anyhow::{anyhow, bail, Context, Result};
use chrono::{DateTime, Utc};
use rcgen::{
    BasicConstraints, CertificateParams, CidrSubnet, DistinguishedName, DnType, ExtendedKeyUsagePurpose,
    GeneralSubtree, IsCa, Issuer, KeyPair, KeyUsagePurpose, NameConstraints, SanType,
};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use ss_crypto::Dek;
use time::{Duration, OffsetDateTime};
use zeroize::Zeroizing;

/// Validité de l'autorité. La remplacer oblige à réimporter son certificat sur
/// chaque poste.
const VALIDITE_AUTORITE: Duration = Duration::days(3650);
/// Validité du certificat d'un serveur.
const VALIDITE_SERVEUR: Duration = Duration::days(90);
/// Un certificat de serveur est remplacé quand il lui reste moins que cela.
const RENOUVELER_AVANT: Duration = Duration::days(30);
/// Tolérance pour les postes dont l'horloge retarde.
const MARGE_HORLOGE: Duration = Duration::days(1);

/// Contexte du chiffrement de la clé privée, suivi de l'empreinte.
const CONTEXTE: &str = "amane/autorite-tls/v1/";

/// Adresses que l'autorité peut certifier : réseaux privés, lien local,
/// boucle locale et Tailscale (100.64.0.0/10).
const RESEAUX: [(&str, u8); 9] = [
    ("10.0.0.0", 8),
    ("172.16.0.0", 12),
    ("192.168.0.0", 16),
    ("100.64.0.0", 10),
    ("169.254.0.0", 16),
    ("127.0.0.0", 8),
    ("fc00::", 7),
    ("fe80::", 10),
    ("::1", 128),
];
/// Noms que l'autorité peut certifier, sous-domaines compris : aucun n'existe
/// sur Internet.
const DOMAINES: [&str; 5] = ["local", "lan", "internal", "home.arpa", "localhost"];

// ── Autorité ──────────────────────────────────────────────────────────────────

/// L'autorité telle que la base la conserve : rien n'y est secret en clair.
#[derive(Clone, PartialEq, Eq)]
pub struct Scellee {
    /// Certificat public (DER).
    pub certificat: Vec<u8>,
    /// Clé privée (PKCS#8), chiffrée par la DEK.
    cle_chiffree: Vec<u8>,
}

/// Certificat d'un serveur, avec sa clé. Pas de `Debug` : il porte un secret.
pub struct CertificatServeur {
    pub certificat: CertificateDer<'static>,
    pub cle: PrivateKeyDer<'static>,
    pub expire: OffsetDateTime,
    /// Noms et adresses couverts.
    pub noms: Vec<String>,
}

/// Empreinte SHA-256 d'un certificat, à comparer à l'œil.
pub fn empreinte(certificat: &[u8]) -> String {
    Sha256::digest(certificat).iter().map(|o| format!("{o:02X}")).collect::<Vec<_>>().join(":")
}

/// L'empreinte saisie est-elle celle de ce certificat ? Tolère la casse, les
/// espaces et les deux-points ; exige les 64 chiffres.
pub fn empreinte_correspond(certificat: &[u8], saisie: &str) -> bool {
    let nettoyer =
        |t: &str| t.chars().filter(|c| !matches!(c, ':' | ' ' | '-')).collect::<String>().to_ascii_uppercase();
    nettoyer(saisie) == nettoyer(&empreinte(certificat))
}

impl Scellee {
    /// Crée l'autorité d'une PME.
    pub fn creer(dek: &Dek, pme: &str, maintenant: OffsetDateTime) -> Result<Self> {
        let cle = KeyPair::generate().context("clé de l'autorité")?;
        let mut p = CertificateParams::default();
        p.distinguished_name = nom(&format!("AMANE - {pme}"));
        p.not_before = maintenant - MARGE_HORLOGE;
        p.not_after = maintenant + VALIDITE_AUTORITE;
        // Signe des serveurs, jamais une autre autorité.
        p.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
        p.key_usages = vec![KeyUsagePurpose::KeyCertSign];
        p.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        p.name_constraints = Some(NameConstraints { permitted_subtrees: perimetre(), excluded_subtrees: vec![] });
        let certificat = p.self_signed(&cle).context("certificat de l'autorité")?.der().to_vec();

        let pkcs8 = Zeroizing::new(cle.serialize_der());
        let cle_chiffree = dek
            .encrypt_avec_contexte(&pkcs8, contexte(&certificat).as_bytes())
            .map_err(|e| anyhow!("chiffrement de la clé de l'autorité : {e:?}"))?;
        Ok(Self { certificat, cle_chiffree })
    }

    pub fn empreinte(&self) -> String {
        empreinte(&self.certificat)
    }

    /// Signe le certificat d'un serveur. Échoue si la clé n'a pas été chiffrée
    /// par cette DEK, ou pour un autre certificat.
    pub fn certifier(&self, dek: &Dek, noms: &[SanType], maintenant: OffsetDateTime) -> Result<CertificatServeur> {
        if noms.is_empty() {
            bail!("aucun nom à certifier");
        }
        let pkcs8 = Zeroizing::new(
            dek.decrypt_avec_contexte(&self.cle_chiffree, contexte(&self.certificat).as_bytes())
                .map_err(|_| anyhow!("la DEK de cette machine n'ouvre pas l'autorité de la PME"))?,
        );
        let cle_autorite = KeyPair::try_from(pkcs8.as_slice()).context("clé de l'autorité illisible")?;
        let autorite = Issuer::from_ca_cert_der(&CertificateDer::from(self.certificat.as_slice()), cle_autorite)
            .context("certificat de l'autorité illisible")?;

        let cle = KeyPair::generate().context("clé du serveur")?;
        let expire = maintenant + VALIDITE_SERVEUR;
        let mut p = CertificateParams::default();
        p.distinguished_name = nom("Serveur AMANE");
        p.subject_alt_names = noms.to_vec();
        p.not_before = maintenant - MARGE_HORLOGE;
        p.not_after = expire;
        p.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        p.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        p.use_authority_key_identifier_extension = true;
        let certificat = p.signed_by(&cle, &autorite).context("certificat du serveur")?.der().clone();
        Ok(CertificatServeur {
            certificat,
            cle: PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(cle.serialize_der())),
            expire,
            noms: noms.iter().map(afficher).collect(),
        })
    }
}

impl CertificatServeur {
    pub fn a_renouveler(expire: OffsetDateTime, maintenant: OffsetDateTime) -> bool {
        expire - maintenant < RENOUVELER_AVANT
    }

    /// Configuration TLS du serveur. HTTP/1.1 seulement : le relais vers
    /// l'application hébergée s'appuie sur l'en-tête `Host`.
    pub fn configuration(self) -> Result<rustls::ServerConfig> {
        let fournisseur = Arc::new(rustls::crypto::ring::default_provider());
        let mut config = rustls::ServerConfig::builder_with_provider(fournisseur)
            .with_safe_default_protocol_versions()?
            .with_no_client_auth()
            .with_single_cert(vec![self.certificat], self.cle)?;
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        Ok(config)
    }
}

fn contexte(certificat: &[u8]) -> String {
    format!("{CONTEXTE}{}", empreinte(certificat))
}

fn nom(commun: &str) -> DistinguishedName {
    let mut n = DistinguishedName::new();
    // 64 caractères au plus (X.520), comptés en caractères.
    n.push(DnType::CommonName, commun.chars().take(64).collect::<String>());
    n
}

fn perimetre() -> Vec<GeneralSubtree> {
    let reseaux = RESEAUX.iter().map(|(adresse, prefixe)| {
        let adresse: IpAddr = adresse.parse().expect("réseau constant");
        GeneralSubtree::IpAddress(CidrSubnet::from_addr_prefix(adresse, *prefixe))
    });
    let domaines = DOMAINES.iter().map(|d| GeneralSubtree::DnsName(d.to_string()));
    reseaux.chain(domaines).collect()
}

fn afficher(nom: &SanType) -> String {
    match nom {
        SanType::IpAddress(ip) => ip.to_string(),
        SanType::DnsName(n) => n.to_string(),
        autre => format!("{autre:?}"),
    }
}

// ── Noms d'un serveur ─────────────────────────────────────────────────────────

/// L'autorité peut-elle certifier cette adresse ?
fn adresse_couverte(ip: IpAddr) -> bool {
    fn bits(ip: IpAddr) -> (u128, u32) {
        match ip {
            IpAddr::V4(v) => (u128::from(u32::from(v)), 32),
            IpAddr::V6(v) => (u128::from(v), 128),
        }
    }
    let (valeur, largeur) = bits(ip);
    RESEAUX.iter().any(|(adresse, prefixe)| {
        let (reseau, l) = bits(adresse.parse().expect("réseau constant"));
        let decalage = largeur.saturating_sub(u32::from(*prefixe));
        l == largeur && valeur >> decalage == reseau >> decalage
    })
}

/// Noms à inscrire dans le certificat : l'adresse annoncée (`NODE_ADDR`,
/// `ip:port`), `<machine>.local` et l'accès depuis le serveur lui-même. Le nom
/// nu de la machine (`http://pc-compta:9001`) n'est pas certifiable : une
/// contrainte de noms ne sait pas autoriser « tout nom sans domaine ».
pub fn noms_du_serveur(node_addr: &str, machine: &str) -> Vec<SanType> {
    let mut noms = Vec::new();
    let hote = node_addr.rsplit_once(':').map_or(node_addr, |(h, _)| h).trim_matches(['[', ']']);
    match hote.parse::<IpAddr>() {
        Ok(ip) if ip.is_loopback() => {}
        Ok(ip) if adresse_couverte(ip) => noms.push(SanType::IpAddress(ip)),
        Ok(ip) => println!("  HTTPS    : {ip} n'est pas une adresse privée, elle ne sera pas certifiée"),
        Err(_) => println!("  HTTPS    : adresse du serveur inconnue (NODE_ADDR={node_addr:?}), elle ne sera pas certifiée"),
    }
    let machine = machine.trim().to_ascii_lowercase();
    let valide = |e: &str| {
        (1..=63).contains(&e.len())
            && !e.starts_with('-')
            && !e.ends_with('-')
            && e.bytes().all(|o| o.is_ascii_alphanumeric() || o == b'-')
    };
    if !machine.is_empty() && machine.split('.').all(valide) {
        let complet = if DOMAINES.iter().any(|d| machine.ends_with(&format!(".{d}"))) {
            machine
        } else {
            format!("{}.local", machine.split('.').next().unwrap_or_default())
        };
        noms.extend(complet.try_into().map(SanType::DnsName));
    }
    noms.push(SanType::IpAddress(IpAddr::from([127, 0, 0, 1])));
    noms.extend("localhost".try_into().map(SanType::DnsName));
    noms
}

// ── Base `amane` ──────────────────────────────────────────────────────────────

pub async fn migrer(pool: &PgPool) -> Result<()> {
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS autorite_tls (
            id           SMALLINT    PRIMARY KEY DEFAULT 1 CHECK (id = 1),
            certificat   BYTEA       NOT NULL,
            cle_chiffree BYTEA       NOT NULL,
            creee_le     TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            -- « HTTPS seul » : qui l'a activé et quand ; NULL = HTTP encore servi.
            https_seul_par TEXT,
            https_seul_le  TIMESTAMPTZ
        )",
    )
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn lire(pool: &PgPool) -> Result<Option<Scellee>> {
    let ligne: Option<(Vec<u8>, Vec<u8>)> =
        sqlx::query_as("SELECT certificat, cle_chiffree FROM autorite_tls WHERE id = 1").fetch_optional(pool).await?;
    Ok(ligne.map(|(certificat, cle_chiffree)| Scellee { certificat, cle_chiffree }))
}

/// Lit l'autorité, ou la crée si la PME n'en a pas encore. Deux serveurs qui la
/// créent en même temps retiennent la même : la première enregistrée.
pub async fn lire_ou_creer(pool: &PgPool, dek: &Dek, pme: &str) -> Result<Scellee> {
    if let Some(existante) = lire(pool).await? {
        return Ok(existante);
    }
    let neuve = Scellee::creer(dek, pme, OffsetDateTime::now_utc())?;
    let creee = sqlx::query(
        "INSERT INTO autorite_tls (id, certificat, cle_chiffree) VALUES (1, $1, $2) ON CONFLICT (id) DO NOTHING",
    )
    .bind(&neuve.certificat)
    .bind(&neuve.cle_chiffree)
    .execute(pool)
    .await?
    .rows_affected()
        == 1;
    if creee {
        println!("  HTTPS    : autorité de la PME créée, empreinte {}", neuve.empreinte());
    }
    lire(pool).await?.ok_or_else(|| anyhow!("autorité de la PME absente après sa création"))
}

/// « HTTPS seul » activé ? Par qui, et quand.
pub async fn https_seul(pool: &PgPool) -> Result<Option<(String, DateTime<Utc>)>> {
    let ligne: Option<(Option<String>, Option<DateTime<Utc>>)> =
        sqlx::query_as("SELECT https_seul_par, https_seul_le FROM autorite_tls WHERE id = 1")
            .fetch_optional(pool)
            .await?;
    Ok(ligne.and_then(|(par, le)| Some((par.unwrap_or_default(), le?))))
}

/// Active (`Some(qui)`) ou désactive (`None`) « HTTPS seul » pour le cluster.
pub async fn regler_https_seul(pool: &PgPool, par: Option<&str>) -> Result<()> {
    let n = sqlx::query(
        "UPDATE autorite_tls SET https_seul_par = $1,
           https_seul_le = CASE WHEN $1::text IS NULL THEN NULL ELSE NOW() END WHERE id = 1",
    )
    .bind(par)
    .execute(pool)
    .await?
    .rows_affected();
    if n != 1 {
        bail!("la PME n'a pas encore d'autorité");
    }
    Ok(())
}

/// Remplace l'autorité (`ss-node autorite --recreer`) : les postes doivent
/// importer le nouveau certificat. « HTTPS seul » reste tel quel : remplacer
/// l'autorité ne doit pas rouvrir le HTTP en silence.
pub async fn remplacer(pool: &PgPool, dek: &Dek, pme: &str) -> Result<Scellee> {
    let neuve = Scellee::creer(dek, pme, OffsetDateTime::now_utc())?;
    sqlx::query(
        "INSERT INTO autorite_tls (id, certificat, cle_chiffree) VALUES (1, $1, $2)
         ON CONFLICT (id) DO UPDATE SET certificat = EXCLUDED.certificat,
           cle_chiffree = EXCLUDED.cle_chiffree, creee_le = NOW()",
    )
    .bind(&neuve.certificat)
    .bind(&neuve.cle_chiffree)
    .execute(pool)
    .await?;
    Ok(neuve)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn maintenant() -> OffsetDateTime {
        OffsetDateTime::now_utc()
    }

    fn textes(noms: &[SanType]) -> Vec<String> {
        noms.iter().map(afficher).collect()
    }

    #[test]
    fn noms_certifies() {
        assert_eq!(
            textes(&noms_du_serveur("192.168.1.10:9001", "PC-Compta")),
            ["192.168.1.10", "pc-compta.local", "127.0.0.1", "localhost"]
        );
        // Domaine Windows interne conservé ; domaine public ramené à `.local`.
        assert!(textes(&noms_du_serveur("10.0.0.1:9001", "srv.pme.local")).contains(&"srv.pme.local".into()));
        let public = textes(&noms_du_serveur("10.0.0.1:9001", "srv.exemple.com"));
        assert!(public.contains(&"srv.local".into()) && !public.iter().any(|n| n.contains("exemple")));
        // Adresse publique, nom invalide, adresse absente : écartés, sans échec.
        assert_eq!(textes(&noms_du_serveur("8.8.8.8:9001", "nom invalide")), ["127.0.0.1", "localhost"]);
        assert_eq!(textes(&noms_du_serveur("", "")), ["127.0.0.1", "localhost"]);
        assert!(textes(&noms_du_serveur("[fd00::5]:9001", "")).contains(&"fd00::5".into()));
    }

    #[test]
    fn adresses_couvertes() {
        for ip in ["10.1.2.3", "172.31.0.1", "192.168.0.1", "100.64.0.6", "100.127.255.1", "fd12::1"] {
            assert!(adresse_couverte(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["8.8.8.8", "172.32.0.1", "100.128.0.1", "192.169.0.1", "2001:db8::1", "::a00:1"] {
            assert!(!adresse_couverte(ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn une_autre_dek_n_ouvre_pas_l_autorite() {
        let dek = Dek::generate();
        let a = Scellee::creer(&dek, "PME", maintenant()).unwrap();
        let noms = noms_du_serveur("10.0.0.1:9001", "a");
        assert!(a.certifier(&dek, &noms, maintenant()).is_ok());
        assert!(a.certifier(&Dek::generate(), &noms, maintenant()).is_err());
    }

    #[test]
    fn certificat_et_cle_indissociables() {
        // Même DEK : seul le lien à l'empreinte peut détecter l'échange.
        let dek = Dek::generate();
        let a = Scellee::creer(&dek, "PME", maintenant()).unwrap();
        let b = Scellee::creer(&dek, "PME", maintenant()).unwrap();
        let melange = Scellee { certificat: a.certificat.clone(), cle_chiffree: b.cle_chiffree };
        assert!(melange.certifier(&dek, &noms_du_serveur("10.0.0.1:9001", "a"), maintenant()).is_err());
    }

    #[test]
    fn la_cle_privee_n_est_pas_en_clair() {
        let dek = Dek::generate();
        let a = Scellee::creer(&dek, "PME", maintenant()).unwrap();
        let claire = dek.decrypt_avec_contexte(&a.cle_chiffree, contexte(&a.certificat).as_bytes()).unwrap();
        assert!(KeyPair::try_from(claire.as_slice()).is_ok());
        assert!(KeyPair::try_from(a.cle_chiffree.as_slice()).is_err());
        assert!(!a.cle_chiffree.windows(16).any(|f| f == &claire[claire.len() - 16..]));
    }

    #[test]
    fn empreinte_saisie_a_la_main() {
        let a = Scellee::creer(&Dek::generate(), "PME", maintenant()).unwrap();
        let e = a.empreinte();
        assert!(empreinte_correspond(&a.certificat, &e));
        assert!(empreinte_correspond(&a.certificat, &e.replace(':', "").to_lowercase()));
        for fausse in ["", &e[..e.len() - 3], &format!("{e}:00"), &"00:".repeat(32)] {
            assert!(!empreinte_correspond(&a.certificat, fausse), "{fausse}");
        }
    }

    #[test]
    fn renouvellement_avant_l_echeance() {
        let t = maintenant();
        assert!(!CertificatServeur::a_renouveler(t + Duration::days(31), t));
        assert!(CertificatServeur::a_renouveler(t + Duration::days(29), t));
        assert!(CertificatServeur::a_renouveler(t - Duration::days(1), t));
    }

    /// Intégration avec un vrai PostgreSQL (`AMANE_TEST_PG`, voir `licence.rs`) :
    /// des créations simultanées donnent une seule autorité.
    #[tokio::test]
    async fn creation_simultanee_une_seule_autorite() {
        let Ok(url) = std::env::var("AMANE_TEST_PG") else {
            eprintln!("AMANE_TEST_PG non défini — intégration PostgreSQL ignorée");
            return;
        };
        let admin = PgPool::connect(&format!("{url}/postgres")).await.unwrap();
        for q in ["DROP DATABASE IF EXISTS autorite_test WITH (FORCE)", "CREATE DATABASE autorite_test"] {
            sqlx::query(q).execute(&admin).await.unwrap();
        }
        let pool = PgPool::connect(&format!("{url}/autorite_test")).await.unwrap();
        migrer(&pool).await.unwrap();
        let dek = Dek::generate();
        let (a, b, c) = tokio::join!(
            lire_ou_creer(&pool, &dek, "PME"),
            lire_ou_creer(&pool, &dek, "PME"),
            lire_ou_creer(&pool, &dek, "PME")
        );
        let (a, b, c) = (a.unwrap(), b.unwrap(), c.unwrap());
        assert!(a == b && b == c);
        assert!(a.certifier(&dek, &noms_du_serveur("10.0.0.1:9001", "a"), maintenant()).is_ok());
        // « HTTPS seul » : réglage du cluster, conservé si l'autorité change.
        assert!(https_seul(&pool).await.unwrap().is_none());
        regler_https_seul(&pool, Some("gerant")).await.unwrap();
        assert_eq!(https_seul(&pool).await.unwrap().unwrap().0, "gerant");
        // Remplacement volontaire : une autre autorité, lue ensuite par tous.
        let neuve = remplacer(&pool, &dek, "PME").await.unwrap();
        assert!(neuve != a && lire(&pool).await.unwrap() == Some(neuve));
        assert!(https_seul(&pool).await.unwrap().is_some());
        regler_https_seul(&pool, None).await.unwrap();
        assert!(https_seul(&pool).await.unwrap().is_none());
        pool.close().await;
        sqlx::query("DROP DATABASE autorite_test WITH (FORCE)").execute(&admin).await.unwrap();
    }
}
