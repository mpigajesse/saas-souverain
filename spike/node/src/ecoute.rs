//! Port web du nœud : HTTP et HTTPS sur le même port (S3d).
//!
//! Les employés gardent leurs favoris (`http://<serveur>:9001`) pendant que
//! l'autorité de la PME est importée sur leurs postes. Le premier octet reçu
//! dit si le client parle TLS ; chaque requête porte ensuite son `Canal`.
//!
//! La console a son propre port (`CONSOLE_PORT`, APP-01) : pour un navigateur,
//! c'est une autre origine que l'application hébergée, dont les scripts ne
//! peuvent donc ni lire la console ni agir sur elle.
//!
//! La console `/amane/`, elle, n'attend pas : mots de passe, codes d'enrôlement
//! et parts de récupération y circulent, et un mot de passe lu en clair
//! suffirait pour ouvrir ensuite une session chiffrée. Dès que la PME a son
//! autorité, la console n'est plus servie qu'en HTTPS.

use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use axum::extract::{ConnectInfo, OriginalUri, Request, State};
use axum::http::uri::Authority;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::Router;
use hyper::server::conn::http1;
use hyper::service::{service_fn, Service};
use hyper_util::rt::TokioIo;
use hyper_util::service::TowerToHyperService;
use rcgen::SanType;
use sqlx::PgPool;
use ss_crypto::Dek;
use time::OffsetDateTime;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::TlsAcceptor;

use crate::autorite::{self, CertificatServeur};

/// Premier octet d'une connexion TLS (enregistrement « handshake »).
const DEBUT_TLS: u8 = 0x16;
/// Délai laissé au client pour son premier octet, puis pour la poignée TLS.
const DELAI_OUVERTURE: Duration = Duration::from_secs(30);
/// Période de vérification de l'autorité : avant d'être prêt, puis ensuite.
const PERIODE_PREPARATION: Duration = Duration::from_secs(5);
const PERIODE_SURVEILLANCE: Duration = Duration::from_secs(60);

/// Page d'import de l'autorité sur un poste, et certificat : publics, en HTTP
/// comme en HTTPS, puisqu'ils servent avant l'import.
pub const CHEMIN_IMPORT: &str = "/amane/certificat";
pub const CHEMIN_AUTORITE: &str = "/amane/autorite.crt";

/// Comment la requête est arrivée.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Canal {
    Clair,
    Chiffre,
}

impl Canal {
    /// Canal d'une requête ; en clair par défaut.
    pub fn de(extensions: &axum::http::Extensions) -> Self {
        extensions.get::<Canal>().copied().unwrap_or(Canal::Clair)
    }

    pub fn chiffre(self) -> bool {
        self == Canal::Chiffre
    }

    pub fn schema(self) -> &'static str {
        match self {
            Canal::Clair => "http",
            Canal::Chiffre => "https",
        }
    }
}

// ── État du HTTPS ─────────────────────────────────────────────────────────────

enum Etat {
    /// Autorité pas encore lue ni créée (base injoignable, démarrage).
    EnPreparation,
    /// Serveur non enrôlé : il ne peut pas ouvrir l'autorité de la PME.
    SansDek { autorite_existe: bool },
    Pret {
        config: Arc<rustls::ServerConfig>,
        /// Certificat public de l'autorité (DER), à importer sur les postes.
        autorite: Vec<u8>,
        expire: OffsetDateTime,
        /// Adresse réseau certifiée de ce serveur, telle qu'écrite dans une URL.
        adresse: Option<String>,
    },
    /// Autorité présente mais inutilisable : une action humaine est requise.
    Erreur(String),
}

/// HTTPS de ce serveur, partagé entre l'écoute, la console et sa surveillance.
pub struct Https {
    etat: RwLock<Etat>,
    /// « HTTPS seul » : `None` tant que la base n'a pas été lue.
    seul: RwLock<Option<bool>>,
}

impl Default for Https {
    fn default() -> Self {
        Self { etat: RwLock::new(Etat::EnPreparation), seul: RwLock::new(None) }
    }
}

/// Que faire d'une requête arrivée en clair ?
#[derive(Debug, PartialEq, Eq)]
enum EnClair {
    Servir,
    Rediriger,
    Refuser(String),
}

impl Https {
    fn configuration(&self) -> Option<Arc<rustls::ServerConfig>> {
        match &*self.etat.read().unwrap() {
            Etat::Pret { config, .. } => Some(config.clone()),
            _ => None,
        }
    }

    /// Certificat public de l'autorité, si ce serveur a pu l'ouvrir : jamais un
    /// certificat seulement lu dans la base.
    pub fn autorite(&self) -> Option<Vec<u8>> {
        match &*self.etat.read().unwrap() {
            Etat::Pret { autorite, .. } => Some(autorite.clone()),
            _ => None,
        }
    }

    /// Adresse à donner aux autres machines.
    pub fn adresse(&self) -> Option<String> {
        match &*self.etat.read().unwrap() {
            Etat::Pret { adresse, .. } => adresse.clone(),
            _ => None,
        }
    }

    pub fn definir_seul(&self, seul: bool) {
        *self.seul.write().unwrap() = Some(seul);
    }

    pub fn pret(&self) -> bool {
        matches!(&*self.etat.read().unwrap(), Etat::Pret { .. })
    }

    /// État annoncé au portail, qui en tire le lien à proposer. Vide : inconnu.
    pub fn code(&self) -> &'static str {
        match (&*self.etat.read().unwrap(), *self.seul.read().unwrap()) {
            (Etat::Pret { .. }, Some(true)) => "seul",
            (Etat::Pret { .. }, Some(false)) => "transition",
            (Etat::SansDek { autorite_existe: true }, _) => "a_enroler",
            (Etat::Erreur(_), _) => "erreur",
            _ => "",
        }
    }

    fn changer(&self, etat: Etat) {
        *self.etat.write().unwrap() = etat;
    }

    fn application_en_clair(&self) -> EnClair {
        match *self.seul.read().unwrap() {
            Some(false) => EnClair::Servir,
            None => EnClair::Refuser("Le serveur démarre. Réessayez dans quelques instants.".into()),
            Some(true) => match &*self.etat.read().unwrap() {
                Etat::Pret { .. } => EnClair::Rediriger,
                Etat::SansDek { .. } => EnClair::Refuser(
                    "Serveur à enrôler : il ne peut pas encore servir l'application de façon chiffrée. \
                     Utilisez l'adresse d'un autre serveur."
                        .into(),
                ),
                _ => EnClair::Refuser(
                    "La connexion chiffrée n'est pas disponible sur ce serveur. Prévenez l'administrateur.".into(),
                ),
            },
        }
    }

    fn console_en_clair(&self) -> EnClair {
        match &*self.etat.read().unwrap() {
            Etat::Pret { .. } => EnClair::Rediriger,
            // Cluster dont aucun serveur n'a encore créé l'autorité : comme avant.
            Etat::SansDek { autorite_existe: false } => EnClair::Servir,
            Etat::SansDek { autorite_existe: true } => EnClair::Refuser(
                "Ce serveur n'est pas encore enrôlé : il ne peut pas servir la console de façon chiffrée. \
                 Ouvrez la console d'un serveur déjà enrôlé, générez-y un code, puis saisissez-le ici."
                    .into(),
            ),
            Etat::EnPreparation => {
                EnClair::Refuser("La connexion chiffrée se prépare. Réessayez dans quelques instants.".into())
            }
            Etat::Erreur(e) => EnClair::Refuser(format!(
                "Connexion chiffrée impossible : {e}. Sur ce serveur, en administrateur : \
                 docker exec ss-node ss-node autorite"
            )),
        }
    }

    /// Relit « HTTPS seul ». Base injoignable : dernière valeur connue.
    async fn actualiser_seul(&self, pool: &PgPool) {
        if let Ok(reglage) = autorite::https_seul(pool).await {
            let seul = reglage.is_some();
            let avant = self.seul.read().unwrap().unwrap_or(false);
            if avant != seul {
                println!("  HTTPS    : {}", if seul { "HTTPS seul activé" } else { "HTTP de nouveau accepté" });
            }
            self.definir_seul(seul);
        }
    }

    /// Lit ou crée l'autorité, puis renouvelle le certificat si nécessaire.
    async fn actualiser(&self, pool: &PgPool, dek: Option<&Dek>, pme: &str, noms: &[SanType]) {
        let Some(dek) = dek else {
            if let Ok(a) = autorite::lire(pool).await {
                self.changer(Etat::SansDek { autorite_existe: a.is_some() });
            }
            return;
        };
        let scellee = match autorite::lire_ou_creer(pool, dek, pme).await {
            Ok(s) => s,
            Err(e) => {
                // Déjà prêt : le certificat en mémoire reste bon sans la base.
                if !self.pret() {
                    println!("  HTTPS    : en attente de l'autorité de la PME — {e:#}");
                }
                return;
            }
        };
        let maintenant = OffsetDateTime::now_utc();
        if let Etat::Pret { autorite, expire, .. } = &*self.etat.read().unwrap() {
            if *autorite == scellee.certificat && !CertificatServeur::a_renouveler(*expire, maintenant) {
                return;
            }
        }
        let prepare = scellee.certifier(dek, noms, maintenant).and_then(|c| {
            let (expire, certifies) = (c.expire, c.noms.join(", "));
            Ok((Arc::new(c.configuration()?), expire, certifies))
        });
        match prepare {
            Ok((config, expire, certifies)) => {
                println!("  HTTPS    : certificat jusqu'au {} pour {certifies}", expire.date());
                println!("  HTTPS    : empreinte de l'autorité de la PME {}", scellee.empreinte());
                let adresse = noms.iter().find_map(|n| match n {
                    SanType::IpAddress(IpAddr::V6(ip)) if !ip.is_loopback() => Some(format!("[{ip}]")),
                    SanType::IpAddress(ip) if !ip.is_loopback() => Some(ip.to_string()),
                    _ => None,
                });
                self.changer(Etat::Pret { config, autorite: scellee.certificat, expire, adresse });
            }
            Err(e) => {
                let motif = format!("{e:#}");
                // Dit une fois, pas à chaque essai.
                if matches!(&*self.etat.read().unwrap(), Etat::Erreur(m) if *m == motif) {
                    return;
                }
                println!("  HTTPS    : certificat impossible — {motif}");
                if !self.pret() {
                    self.changer(Etat::Erreur(motif));
                }
            }
        }
    }

    /// Tient l'autorité et le certificat à jour, tant que le nœud tourne.
    pub async fn surveiller(self: Arc<Self>, pool: PgPool, dek: Option<Arc<Dek>>, pme: String, noms: Vec<SanType>) {
        // Table créée dès que le primaire répond, puis plus jamais : la recréer
        // gênerait une restauration en cours (`pg_restore --clean`).
        while let Err(e) = autorite::migrer(&pool).await {
            println!("  HTTPS    : en attente de la base — {e}");
            tokio::time::sleep(PERIODE_PREPARATION).await;
        }
        loop {
            self.actualiser(&pool, dek.as_deref(), &pme, &noms).await;
            self.actualiser_seul(&pool).await;
            tokio::time::sleep(if self.pret() { PERIODE_SURVEILLANCE } else { PERIODE_PREPARATION }).await;
        }
    }
}

// ── Garde de la console ───────────────────────────────────────────────────────

/// Un formulaire de la console vient-il d'une page de ce même serveur ? Une
/// page servie en clair, donc falsifiable, ne doit pas agir sur la console
/// chiffrée : certains navigateurs lui joindraient la session.
fn origine_acceptee(canal: Canal, entetes: &HeaderMap) -> bool {
    let Some(origine) = entetes.get(header::ORIGIN) else {
        return true; // pas un navigateur, ou une simple navigation
    };
    let hote = entetes.get(header::HOST).and_then(|h| h.to_str().ok()).unwrap_or_default();
    origine.to_str().is_ok_and(|o| o.eq_ignore_ascii_case(&format!("{}://{hote}", canal.schema())))
}

/// Intergiciel de la console : HTTPS exigé dès qu'il est possible.
pub async fn garder_console(State(https): State<Arc<Https>>, req: Request, suite: Next) -> Response {
    let canal = Canal::de(req.extensions());
    if !origine_acceptee(canal, req.headers()) {
        return (StatusCode::FORBIDDEN, "Requête refusée : elle ne vient pas de cette console.").into_response();
    }
    let decision = if canal.chiffre() { EnClair::Servir } else { https.console_en_clair() };
    let mut reponse = appliquer(decision, "Console indisponible", req, suite).await;
    // L'application hébergée est sur la même machine : elle ne doit pas pouvoir
    // afficher la console dans un cadre et y détourner les clics.
    let entetes = reponse.headers_mut();
    entetes.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    entetes.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("frame-ancestors 'none'"));
    reponse
}

/// Intergiciel de l'application hébergée : HTTPS exigé si l'administrateur de
/// la PME a activé « HTTPS seul ».
pub async fn garder_application(State(https): State<Arc<Https>>, req: Request, suite: Next) -> Response {
    let chiffre = Canal::de(req.extensions()).chiffre();
    let decision = if chiffre { EnClair::Servir } else { https.application_en_clair() };
    appliquer(decision, "Application indisponible", req, suite).await
}

async fn appliquer(decision: EnClair, titre: &str, req: Request, suite: Next) -> Response {
    match decision {
        EnClair::Servir => suite.run(req).await,
        // 303 : un formulaire envoyé en clair n'est ni traité ni renvoyé.
        EnClair::Rediriger => rediriger("https", None, &req),
        EnClair::Refuser(motif) => (
            StatusCode::SERVICE_UNAVAILABLE,
            Html(format!(
                "<!DOCTYPE html><html lang=\"fr\"><head><meta charset=\"UTF-8\"><title>AMANE</title></head>\
                 <body style=\"font-family:sans-serif;max-width:560px;margin:80px auto;line-height:1.6\">\
                 <h1 style=\"font-size:1.3rem\">{titre}</h1><p>{}</p></body></html>",
                motif.replace('&', "&amp;").replace('<', "&lt;")
            )),
        )
            .into_response(),
    }
}

/// Même chemin, même machine, autre schéma et, au besoin, autre port.
fn rediriger(schema: &str, port: Option<u16>, req: &Request) -> Response {
    // Dans un routeur imbriqué, seul OriginalUri garde `/amane`.
    let uri = req.extensions().get::<OriginalUri>().map_or(req.uri(), |o| &o.0);
    let chemin = uri.path_and_query().map_or("/", |p| p.as_str());
    let hote = req.headers().get(header::HOST).and_then(|h| h.to_str().ok()).and_then(|h| h.parse::<Authority>().ok());
    let Some(hote) = hote else {
        return (StatusCode::BAD_REQUEST, "En-tête Host absent ou invalide.").into_response();
    };
    let cible = match port {
        Some(p) => format!("{}:{p}", hote.host()),
        None => hote.to_string(),
    };
    Redirect::to(&format!("{schema}://{cible}{chemin}")).into_response()
}

/// `/amane` demandé sur le port de l'application : la console est ailleurs. La
/// page d'import reste dans le schéma du visiteur, qui n'a pas encore l'autorité.
pub fn vers_console(https: &Https, port: u16, req: &Request) -> Response {
    let import = matches!(req.uri().path(), CHEMIN_IMPORT | CHEMIN_AUTORITE);
    let schema = if !import && https.pret() { "https" } else { Canal::de(req.extensions()).schema() };
    rediriger(schema, Some(port), req)
}

// ── Écoute ────────────────────────────────────────────────────────────────────

/// Sert `app` en HTTP et en HTTPS sur la même écoute.
pub async fn servir(ecoute: TcpListener, app: Router, https: Arc<Https>) {
    loop {
        match ecoute.accept().await {
            Ok((flux, adresse)) => {
                tokio::spawn(servir_connexion(flux, adresse, app.clone(), https.clone()));
            }
            // Plus de descripteurs, connexion déjà rompue : on continue.
            Err(_) => tokio::time::sleep(Duration::from_millis(200)).await,
        }
    }
}

async fn servir_connexion(flux: TcpStream, adresse: SocketAddr, app: Router, https: Arc<Https>) {
    let mut premier = [0u8; 1];
    match tokio::time::timeout(DELAI_OUVERTURE, flux.peek(&mut premier)).await {
        Ok(Ok(1)) => {}
        _ => return,
    }
    if premier[0] != DEBUT_TLS {
        return servir_http(flux, adresse, Canal::Clair, app).await;
    }
    // Sans certificat, la connexion est fermée : aucun repli en clair.
    let Some(config) = https.configuration() else { return };
    if let Ok(Ok(tls)) = tokio::time::timeout(DELAI_OUVERTURE, TlsAcceptor::from(config).accept(flux)).await {
        servir_http(tls, adresse, Canal::Chiffre, app).await;
    }
}

async fn servir_http<F>(flux: F, adresse: SocketAddr, canal: Canal, app: Router)
where
    F: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let app = TowerToHyperService::new(app);
    let service = service_fn(move |mut req: hyper::Request<hyper::body::Incoming>| {
        req.extensions_mut().insert(ConnectInfo(adresse));
        req.extensions_mut().insert(canal);
        app.call(req)
    });
    // Une connexion rompue par le client n'est pas une erreur du nœud.
    let _ = http1::Builder::new().serve_connection(TokioIo::new(flux), service).await;
}

#[cfg(test)]
pub mod essais {
    use super::*;
    use crate::autorite::Scellee;

    /// Prépare le HTTPS comme `actualiser`, sans base. Renvoie l'autorité.
    pub fn preparer(https: &Https, dek: &Dek, noms: &[SanType]) -> Vec<u8> {
        let scellee = Scellee::creer(dek, "PME", OffsetDateTime::now_utc()).unwrap();
        let c = scellee.certifier(dek, noms, OffsetDateTime::now_utc()).unwrap();
        let expire = c.expire;
        https.changer(Etat::Pret {
            config: Arc::new(c.configuration().unwrap()),
            autorite: scellee.certificat.clone(),
            expire,
            adresse: Some("127.0.0.1".into()),
        });
        https.definir_seul(false);
        scellee.certificat
    }

    pub fn sans_certificat(https: &Https, cas: &str) {
        https.changer(match cas {
            "non enrole" => Etat::SansDek { autorite_existe: true },
            "avant l'autorite" => Etat::SansDek { autorite_existe: false },
            "erreur" => Etat::Erreur("essai".into()),
            _ => Etat::EnPreparation,
        });
    }

    pub async fn ecouter(app: Router, https: Arc<Https>) -> u16 {
        let ecoute = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = ecoute.local_addr().unwrap().port();
        tokio::spawn(servir(ecoute, app, https));
        port
    }

    pub fn client(autorite: Option<&[u8]>) -> reqwest::Client {
        let mut b = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none());
        if let Some(a) = autorite {
            b = b.add_root_certificate(reqwest::Certificate::from_der(a).unwrap());
        }
        b.build().unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::essais::*;
    use super::*;
    use crate::autorite::noms_du_serveur;
    use axum::Extension;

    /// Affiche le canal et l'adresse vus par les gestionnaires.
    fn temoin() -> Router {
        Router::new().fallback(
            |Extension(canal): Extension<Canal>, ConnectInfo(a): ConnectInfo<SocketAddr>| async move {
                format!("{} {}", canal.schema(), a.ip())
            },
        )
    }

    #[tokio::test]
    async fn http_et_https_sur_le_meme_port() {
        let https = Arc::new(Https::default());
        let autorite = preparer(&https, &Dek::generate(), &noms_du_serveur("192.168.1.10:9001", "poste-1"));
        let port = ecouter(temoin(), https).await;

        let avec = client(Some(&autorite));
        for hote in ["127.0.0.1", "localhost"] {
            let r = avec.get(format!("https://{hote}:{port}/factures")).send().await.unwrap();
            assert_eq!(r.text().await.unwrap(), "https 127.0.0.1");
        }
        let r = avec.get(format!("http://127.0.0.1:{port}/factures")).send().await.unwrap();
        assert_eq!(r.text().await.unwrap(), "http 127.0.0.1");
        assert!(
            client(None).get(format!("https://127.0.0.1:{port}/")).send().await.is_err(),
            "sans l'autorité de la PME, le certificat est refusé"
        );
    }

    #[test]
    fn etat_annonce_au_portail() {
        let https = Https::default();
        assert_eq!(https.code(), "");
        https.definir_seul(true);
        for (cas, code) in [("preparation", ""), ("avant l'autorite", ""), ("non enrole", "a_enroler"), ("erreur", "erreur")] {
            sans_certificat(&https, cas);
            assert_eq!(https.code(), code, "{cas}");
        }
        preparer(&https, &Dek::generate(), &noms_du_serveur("", ""));
        assert_eq!(https.code(), "transition");
        https.definir_seul(true);
        assert_eq!(https.code(), "seul");
    }

    /// Volée, l'autorité ne doit pas permettre d'imiter un site public.
    #[tokio::test]
    async fn autorite_limitee_au_reseau_local() {
        for (nom, accepte) in [("pc-compta.local", true), ("banque.example.com", false)] {
            let https = Arc::new(Https::default());
            let autorite = preparer(&https, &Dek::generate(), &[SanType::DnsName(nom.try_into().unwrap())]);
            let port = ecouter(temoin(), https).await;
            let c = reqwest::Client::builder()
                .add_root_certificate(reqwest::Certificate::from_der(&autorite).unwrap())
                .resolve(nom, SocketAddr::from(([127, 0, 0, 1], port)))
                .build()
                .unwrap();
            let r = c.get(format!("https://{nom}:{port}/")).send().await;
            assert_eq!(r.is_ok(), accepte, "{nom} : {r:?}");
        }
    }
}
