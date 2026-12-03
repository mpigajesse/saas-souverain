//! Port web du nœud : HTTP et HTTPS sur le même port (S3d).
//!
//! Les employés gardent leurs favoris (`http://<serveur>:9001`) pendant que
//! l'autorité de la PME est importée sur leurs postes. Le premier octet reçu
//! dit si le client parle TLS ; chaque requête porte ensuite son `Canal`.
//!
//! La console `/amane/`, elle, n'attend pas : mots de passe, codes d'enrôlement
//! et parts de récupération y circulent, et un mot de passe lu en clair
//! suffirait pour ouvrir ensuite une session chiffrée. Dès que la PME a son
//! autorité, la console n'est plus servie qu'en HTTPS.

use std::net::SocketAddr;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use axum::extract::{ConnectInfo, OriginalUri, Request, State};
use axum::http::{header, HeaderMap, StatusCode};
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
    Pret { config: Arc<rustls::ServerConfig>, empreinte: String, expire: OffsetDateTime },
    /// Autorité présente mais inutilisable : une action humaine est requise.
    Erreur(String),
}

/// HTTPS de ce serveur, partagé entre l'écoute, la console et sa surveillance.
pub struct Https(RwLock<Etat>);

impl Default for Https {
    fn default() -> Self {
        Self(RwLock::new(Etat::EnPreparation))
    }
}

/// Que faire d'une requête de la console arrivée en clair ?
#[derive(Debug, PartialEq, Eq)]
enum EnClair {
    Servir,
    Rediriger,
    Refuser(String),
}

impl Https {
    fn configuration(&self) -> Option<Arc<rustls::ServerConfig>> {
        match &*self.0.read().unwrap() {
            Etat::Pret { config, .. } => Some(config.clone()),
            _ => None,
        }
    }

    fn pret(&self) -> bool {
        matches!(&*self.0.read().unwrap(), Etat::Pret { .. })
    }

    fn changer(&self, etat: Etat) {
        *self.0.write().unwrap() = etat;
    }

    fn console_en_clair(&self) -> EnClair {
        match &*self.0.read().unwrap() {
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
        if let Etat::Pret { empreinte, expire, .. } = &*self.0.read().unwrap() {
            if *empreinte == scellee.empreinte() && !CertificatServeur::a_renouveler(*expire, maintenant) {
                return;
            }
        }
        let prepare = scellee.certifier(dek, noms, maintenant).and_then(|c| {
            let (expire, noms) = (c.expire, c.noms.join(", "));
            Ok((Arc::new(c.configuration()?), expire, noms))
        });
        match prepare {
            Ok((config, expire, noms)) => {
                println!("  HTTPS    : certificat jusqu'au {} pour {noms}", expire.date());
                println!("  HTTPS    : empreinte de l'autorité de la PME {}", scellee.empreinte());
                self.changer(Etat::Pret { config, empreinte: scellee.empreinte(), expire });
            }
            Err(e) => {
                let motif = format!("{e:#}");
                // Dit une fois, pas à chaque essai.
                if matches!(&*self.0.read().unwrap(), Etat::Erreur(m) if *m == motif) {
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
        loop {
            self.actualiser(&pool, dek.as_deref(), &pme, &noms).await;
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
    if canal.chiffre() {
        return suite.run(req).await;
    }
    match https.console_en_clair() {
        EnClair::Servir => suite.run(req).await,
        EnClair::Rediriger => {
            // Dans un routeur imbriqué, seul OriginalUri garde `/amane`.
            let uri = req.extensions().get::<OriginalUri>().map_or(req.uri(), |o| &o.0);
            let chemin = uri.path_and_query().map_or("/amane", |p| p.as_str());
            match req.headers().get(header::HOST).and_then(|h| h.to_str().ok()) {
                // 303 : un formulaire envoyé en clair n'est ni traité ni renvoyé.
                Some(hote) => Redirect::to(&format!("https://{hote}{chemin}")).into_response(),
                None => (StatusCode::BAD_REQUEST, "En-tête Host absent.").into_response(),
            }
        }
        EnClair::Refuser(motif) => (
            StatusCode::SERVICE_UNAVAILABLE,
            Html(format!(
                "<!DOCTYPE html><html lang=\"fr\"><head><meta charset=\"UTF-8\"><title>Console AMANE</title></head>\
                 <body style=\"font-family:sans-serif;max-width:560px;margin:80px auto;line-height:1.6\">\
                 <h1 style=\"font-size:1.3rem\">Console indisponible</h1><p>{}</p></body></html>",
                motif.replace('&', "&amp;").replace('<', "&lt;")
            )),
        )
            .into_response(),
    }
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
mod tests {
    use super::*;
    use crate::autorite::{noms_du_serveur, Scellee};
    use axum::routing::get;
    use axum::{middleware, Extension};

    /// Prépare le HTTPS comme `actualiser`, sans base. Renvoie le PEM de l'autorité.
    fn preparer(https: &Https, noms: &[SanType]) -> reqwest::Certificate {
        let dek = Dek::generate();
        let scellee = Scellee::creer(&dek, "PME", OffsetDateTime::now_utc()).unwrap();
        let c = scellee.certifier(&dek, noms, OffsetDateTime::now_utc()).unwrap();
        let expire = c.expire;
        https.changer(Etat::Pret {
            config: Arc::new(c.configuration().unwrap()),
            empreinte: scellee.empreinte(),
            expire,
        });
        reqwest::Certificate::from_der(&scellee.certificat).unwrap()
    }

    /// Même montage que `web::serve` : console gardée, application à la racine.
    async fn demarrer(https: Arc<Https>) -> u16 {
        let console = Router::new()
            .route("/login", get(|| async { "console" }).post(|| async { "connecté" }))
            .layer(middleware::from_fn_with_state(https.clone(), garder_console))
            .route("/api/enrolement", get(|| async { "enrolement" }));
        let app = Router::new().nest("/amane", console).fallback(
            |Extension(canal): Extension<Canal>, ConnectInfo(a): ConnectInfo<SocketAddr>| async move {
                format!("{} {}", canal.schema(), a.ip())
            },
        );
        let ecoute = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = ecoute.local_addr().unwrap().port();
        tokio::spawn(servir(ecoute, app, https));
        port
    }

    fn client(ca: Option<reqwest::Certificate>) -> reqwest::Client {
        let mut b = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none());
        if let Some(ca) = ca {
            b = b.add_root_certificate(ca);
        }
        b.build().unwrap()
    }

    #[tokio::test]
    async fn http_et_https_sur_le_meme_port() {
        let https = Arc::new(Https::default());
        let ca = preparer(&https, &noms_du_serveur("192.168.1.10:9001", "poste-1"));
        let port = demarrer(https).await;

        let avec = client(Some(ca));
        for hote in ["127.0.0.1", "localhost"] {
            let r = avec.get(format!("https://{hote}:{port}/factures")).send().await.unwrap();
            assert_eq!(r.text().await.unwrap(), "https 127.0.0.1");
        }
        let r = avec.get(format!("http://127.0.0.1:{port}/factures")).send().await.unwrap();
        assert_eq!(r.text().await.unwrap(), "http 127.0.0.1", "les favoris http:// marchent encore");
        assert!(
            client(None).get(format!("https://127.0.0.1:{port}/")).send().await.is_err(),
            "sans l'autorité de la PME, le certificat est refusé"
        );
    }

    #[tokio::test]
    async fn console_en_https_seulement() {
        let https = Arc::new(Https::default());
        let ca = preparer(&https, &noms_du_serveur("", ""));
        let port = demarrer(https).await;
        let c = client(Some(ca));
        let (clair, chiffre) = (format!("http://127.0.0.1:{port}"), format!("https://127.0.0.1:{port}"));

        for requete in [c.get(format!("{clair}/amane/login?x=1")), c.post(format!("{clair}/amane/login?x=1"))] {
            let r = requete.send().await.unwrap();
            assert_eq!(r.status(), 303);
            assert_eq!(r.headers()["location"], format!("{chiffre}/amane/login?x=1"));
        }
        let r = c.get(format!("{chiffre}/amane/login")).send().await.unwrap();
        assert_eq!(r.text().await.unwrap(), "console");
        // Enrôlement : encore en clair jusqu'à l'étape 2.
        let r = c.get(format!("{clair}/amane/api/enrolement")).send().await.unwrap();
        assert_eq!(r.text().await.unwrap(), "enrolement");
    }

    #[tokio::test]
    async fn formulaire_d_une_autre_origine_refuse() {
        let https = Arc::new(Https::default());
        let ca = preparer(&https, &noms_du_serveur("", ""));
        let port = demarrer(https).await;
        let c = client(Some(ca));
        let url = format!("https://127.0.0.1:{port}/amane/login");
        for (origine, attendu) in [
            (format!("https://127.0.0.1:{port}"), 200),
            (format!("http://127.0.0.1:{port}"), 403),
            ("https://ailleurs.example".to_string(), 403),
            ("null".to_string(), 403),
        ] {
            let r = c.post(&url).header("origin", &origine).send().await.unwrap();
            assert_eq!(r.status(), attendu, "{origine}");
        }
    }

    #[tokio::test]
    async fn sans_certificat_la_console_ne_retombe_pas_en_clair() {
        let https = Arc::new(Https::default());
        let port = demarrer(https.clone()).await;
        let c = client(None);
        let console = format!("http://127.0.0.1:{port}/amane/login");
        for etat in [
            Etat::EnPreparation,
            Etat::SansDek { autorite_existe: true },
            Etat::Erreur("essai".into()),
        ] {
            https.changer(etat);
            assert_eq!(c.get(&console).send().await.unwrap().status(), 503);
            // L'application reste servie pendant la transition.
            assert_eq!(c.get(format!("http://127.0.0.1:{port}/")).send().await.unwrap().status(), 200);
            assert!(c.get(format!("https://127.0.0.1:{port}/")).send().await.is_err());
        }
        // Aucun serveur n'a encore créé l'autorité : la console reste joignable.
        https.changer(Etat::SansDek { autorite_existe: false });
        assert_eq!(c.get(&console).send().await.unwrap().status(), 200);
    }

    /// Volée, l'autorité ne doit pas permettre d'imiter un site public.
    #[tokio::test]
    async fn autorite_limitee_au_reseau_local() {
        for (nom, accepte) in [("pc-compta.local", true), ("banque.example.com", false)] {
            let https = Arc::new(Https::default());
            let ca = preparer(&https, &[SanType::DnsName(nom.try_into().unwrap())]);
            let port = demarrer(https).await;
            let c = reqwest::Client::builder()
                .add_root_certificate(ca)
                .resolve(nom, SocketAddr::from(([127, 0, 0, 1], port)))
                .build()
                .unwrap();
            let r = c.get(format!("https://{nom}:{port}/")).send().await;
            assert_eq!(r.is_ok(), accepte, "{nom} : {r:?}");
        }
    }
}
