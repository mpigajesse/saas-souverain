use std::sync::Arc;

use axum::{
    extract::{Request, State},
    middleware::{self, Next},
    response::{IntoResponse, Redirect, Response},
    routing::{any, get, post},
    Router,
};
use uuid::Uuid;

use crate::auth::{self, AppState};
use crate::application::{relayer, Application};
use crate::auth::routes as auth_routes;
use crate::ecoute::{self, Canal, Https};

// ── Auth middleware ───────────────────────────────────────────────────────────

async fn auth_middleware(
    State(state): State<Arc<AppState>>,
    mut req: Request,
    next: Next,
) -> Response {
    if let Some(user) = resolve_user(&state, Canal::de(req.extensions()), req.headers()).await {
        req.extensions_mut().insert(user);
        return next.run(req).await;
    }
    Redirect::to("/amane/login").into_response()
}

async fn admin_middleware(
    State(state): State<Arc<AppState>>,
    mut req: Request,
    next: Next,
) -> Response {
    match resolve_user(&state, Canal::de(req.extensions()), req.headers()).await {
        Some(user) if user.role == "admin" => {
            req.extensions_mut().insert(user);
            next.run(req).await
        }
        Some(_) => Redirect::to("/amane").into_response(),
        None => Redirect::to("/amane/login").into_response(),
    }
}

async fn resolve_user(
    state: &Arc<AppState>,
    canal: Canal,
    headers: &axum::http::HeaderMap,
) -> Option<crate::auth::User> {
    let cookies = headers
        .get(axum::http::header::COOKIE)?
        .to_str()
        .ok()?;
    let session_id: Uuid = cookies
        .split(';')
        .filter_map(|part| part.trim().split_once('='))
        .find_map(|(nom, valeur)| (nom == auth::nom_cookie(canal)).then_some(valeur.trim()))
        .and_then(|v| v.parse().ok())?;
    auth::get_session_user(&state.pool, session_id, canal).await
}

// ── Routeurs ──────────────────────────────────────────────────────────────────

/// Ports du nœud. `console` est absent sur une pile antérieure à S3d : la
/// console reste alors sur le port de l'application, sinon elle serait
/// injoignable (port non publié).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ports {
    pub web: u16,
    pub console: Option<u16>,
}

impl Ports {
    pub fn depuis_env() -> Self {
        let lire = |nom: &str| std::env::var(nom).ok().and_then(|v| v.trim().parse::<u16>().ok());
        Self::nouveaux(lire("WEB_PORT").unwrap_or(3000), lire("CONSOLE_PORT"))
    }

    fn nouveaux(web: u16, console: Option<u16>) -> Self {
        Self { web, console: console.filter(|c| *c != web) }
    }

    /// Port sur lequel la console est servie.
    pub fn de_la_console(self) -> u16 {
        self.console.unwrap_or(self.web)
    }
}

/// Console du nœud, à monter sous `/amane`.
fn console(state: Arc<AppState>) -> Router {
    let https = state.https.clone();

    // Avant la connexion. L'enrôlement est authentifié par son code à usage
    // unique (étape 4) ; comme le reste, il exige HTTPS (S3d).
    let public_routes = Router::new()
        .route("/login", get(auth_routes::login_page).post(auth_routes::login_post))
        .route("/api/enrolement", post(auth_routes::api_enrolement));

    // Authenticated routes — any logged-in user (employee or admin)
    // Logout is here so that a valid session is required (expired → already logged out)
    let user_routes = Router::new()
        .route("/logout", post(auth_routes::logout))
        .route("/", get(auth_routes::accueil))
        .route_layer(middleware::from_fn_with_state(state.clone(), auth_middleware));

    // Admin-only routes
    let admin_routes = Router::new()
        .route("/admin", get(auth_routes::admin_dashboard))
        .route(
            "/admin/enrolement",
            get(auth_routes::enrolement_page).post(auth_routes::enrolement_emettre),
        )
        // HTTPS du cluster : empreinte, import sur les postes, « HTTPS seul ».
        .route("/admin/https", get(auth_routes::https_page).post(auth_routes::https_regler))
        // Récupération de la DEK après perte totale (étape 8, ADR-010).
        .route(
            "/admin/recuperation",
            get(auth_routes::recuperation_page).post(auth_routes::recuperation_configurer),
        )
        .route("/admin/recuperation/reporter", post(auth_routes::recuperation_reporter))
        .route("/admin/utilisateurs", get(auth_routes::users_list))
        .route(
            "/admin/utilisateurs/nouveau",
            get(auth_routes::user_form).post(auth_routes::user_create),
        )
        .route(
            "/admin/utilisateurs/:id/toggle",
            post(auth_routes::user_toggle),
        )
        .route(
            "/admin/utilisateurs/:id/mdp",
            get(auth_routes::user_mdp_form).post(auth_routes::user_mdp_change),
        )
        .route_layer(middleware::from_fn_with_state(state.clone(), admin_middleware));

    // Certificat public de la PME : servi aussi en HTTP, à des postes qui ne
    // l'ont pas encore importé.
    let import = Router::new()
        .route("/certificat", get(auth_routes::certificat_page))
        .route("/autorite.crt", get(auth_routes::certificat_telecharger));

    public_routes
        .merge(user_routes)
        .merge(admin_routes)
        // HTTPS exigé dès que la PME a son autorité (S3d).
        .layer(middleware::from_fn_with_state(https, ecoute::garder_console))
        .merge(import)
        .with_state(state)
}

/// Routeur du port de l'application, et celui de la console si elle a le sien.
fn routeurs(state: Arc<AppState>, application: Option<Arc<Application>>) -> (Router, Option<Router>) {
    let https = state.https.clone();
    let ports = state.ports;
    let racine = match application {
        Some(application) => Router::new().fallback(move |req: Request| {
            let application = application.clone();
            async move { relayer(&application, req).await }
        }),
        None => Router::new().route("/", get(|| async { Redirect::to("/amane") })),
    }
    .layer(middleware::from_fn_with_state(https.clone(), ecoute::garder_application));

    // `nest` ne sert que `/amane` : sans ce renvoi, `/amane/` répondrait 404.
    let console = Router::new()
        .nest("/amane", console(state))
        .route("/amane/", get(|| async { Redirect::to("/amane") }));
    let Some(port) = ports.console else {
        return (racine.merge(console), None);
    };
    let renvoi = any(move |req: Request| {
        let https = https.clone();
        async move { ecoute::vers_console(&https, port, &req) }
    });
    let web = racine
        .route("/amane", renvoi.clone())
        .route("/amane/", renvoi.clone())
        .route("/amane/*chemin", renvoi);
    let console = console.route("/", get(|| async { Redirect::to("/amane") }));
    (web, Some(console))
}

/// Sert l'application hébergée et la console du nœud, chacune sur son port :
/// l'utilisateur retrouve l'interface de l'application telle que son éditeur
/// l'a conçue (refonte V3, étape 3), sans qu'elle atteigne la console (APP-01).
pub async fn serve(state: Arc<AppState>, application: Option<Arc<Application>>) {
    let (ports, https) = (state.ports, state.https.clone());
    let (web, console) = routeurs(state, application);
    if let (Some(routeur), Some(port)) = (console, ports.console) {
        tokio::spawn(ecouter("console", port, routeur, https.clone()));
    }
    ecouter("interface", ports.web, web, https).await;
}

async fn ecouter(quoi: &str, port: u16, routeur: Router, https: Arc<Https>) {
    match tokio::net::TcpListener::bind(("0.0.0.0", port)).await {
        Ok(prise) => {
            println!("  Web      : {quoi} disponible sur le port {port}");
            ecoute::servir(prise, routeur, https).await;
        }
        Err(e) => println!("  Web      : {quoi} impossible à démarrer sur :{port} — {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::autorite::noms_du_serveur;
    use crate::ecoute::essais::{client, ecouter, preparer, sans_certificat};
    use ss_crypto::Dek;

    const PORTS: Ports = Ports { web: 9001, console: Some(9002) };

    /// État sans base : la connexion n'est ouverte qu'à la première requête SQL.
    fn etat(dek: &Dek, ports: Ports) -> Arc<AppState> {
        let pool = sqlx::postgres::PgPoolOptions::new()
            .acquire_timeout(std::time::Duration::from_millis(200))
            .connect_lazy("postgres://personne@127.0.0.1:1/rien")
            .unwrap();
        let (dek, https) = (Some(Arc::new(dek.clone())), Arc::new(Https::default()));
        Arc::new(AppState::nouveau(pool, "PME".into(), ports, dek, None, https))
    }

    /// Nœud complet : application factice, ports séparés. Renvoie (web, console).
    async fn demarrer(state: &Arc<AppState>) -> (u16, u16) {
        let fausse = Router::new().fallback(|req: Request| async move { format!("APP {}", req.uri().path()) });
        let prise = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", prise.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(prise, fausse).await.unwrap() });
        let application = Arc::new(Application::nouvelle(&url, "/").unwrap());
        let (web, console) = routeurs(state.clone(), Some(application));
        let https = state.https.clone();
        (ecouter(web, https.clone()).await, ecouter(console.expect("port de console"), https).await)
    }

    #[test]
    fn ports_lus() {
        assert_eq!(Ports::nouveaux(9001, Some(9002)).de_la_console(), 9002);
        // Pile antérieure, ou réglage identique : un seul port.
        assert_eq!(Ports::nouveaux(9001, None).de_la_console(), 9001);
        assert_eq!(Ports::nouveaux(9001, Some(9001)).console, None);
    }

    /// APP-01 : deux origines distinctes, aucune ne sert l'autre.
    #[tokio::test]
    async fn console_et_application_separees() {
        let dek = Dek::generate();
        let state = etat(&dek, PORTS);
        let autorite = preparer(&state.https, &dek, &noms_du_serveur("", ""));
        let (web, console) = demarrer(&state).await;
        let c = client(Some(&autorite));

        for chemin in ["/", "/factures", "/amanecer"] {
            let r = c.get(format!("http://127.0.0.1:{web}{chemin}")).send().await.unwrap();
            assert_eq!(r.text().await.unwrap(), format!("APP {chemin}"));
        }
        // Sur le port de l'application, `/amane` ne fait que renvoyer.
        for (chemin, schema) in [
            ("/amane", "https"),
            ("/amane/", "https"),
            ("/amane/admin/enrolement?x=1", "https"),
            ("/amane/inconnu", "https"),
            // Import : le visiteur n'a pas encore l'autorité.
            ("/amane/certificat", "http"),
            ("/amane/autorite.crt", "http"),
        ] {
            let r = c.get(format!("http://127.0.0.1:{web}{chemin}")).send().await.unwrap();
            assert_eq!(r.status(), 303, "{chemin}");
            assert_eq!(r.headers()["location"], format!("{schema}://127.0.0.1:9002{chemin}"));
        }
        // Sur le port de la console, rien n'atteint l'application.
        for chemin in ["/factures", "/amane/inconnu"] {
            let r = c.get(format!("https://127.0.0.1:{console}{chemin}")).send().await.unwrap();
            assert_eq!(r.status(), 404, "{chemin}");
        }
        for (chemin, cible) in [("/", "/amane"), ("/amane/", "/amane"), ("/amane", "/amane/login"), ("/amane/admin", "/amane/login")] {
            let r = c.get(format!("https://127.0.0.1:{console}{chemin}")).send().await.unwrap();
            assert_eq!(r.headers()["location"], cible, "{chemin}");
        }
    }

    /// Ce qu'un script de l'application tenterait : mêmes cookies (un navigateur
    /// ne les sépare pas par port), mais une autre origine.
    #[tokio::test]
    async fn l_application_ne_peut_pas_agir_sur_la_console() {
        let dek = Dek::generate();
        let state = etat(&dek, PORTS);
        let autorite = preparer(&state.https, &dek, &noms_du_serveur("", ""));
        let (web, console) = demarrer(&state).await;
        let c = client(Some(&autorite));
        let url = format!("https://127.0.0.1:{console}/amane/admin/enrolement");
        for origine in [
            format!("https://127.0.0.1:{web}"),
            format!("http://127.0.0.1:{console}"),
            "null".into(),
            "https://x.example".into(),
        ] {
            let r = c.post(&url).header("origin", &origine).send().await.unwrap();
            assert_eq!(r.status(), 403, "{origine}");
        }
        let r = c.post(&url).header("origin", format!("https://127.0.0.1:{console}")).send().await.unwrap();
        assert_eq!(r.status(), 303, "depuis la console : seule la session manque");
        assert_eq!(r.headers()["x-frame-options"], "DENY");
        assert!(r.headers().get("access-control-allow-origin").is_none());
    }

    #[tokio::test]
    async fn la_console_n_est_jamais_servie_en_clair() {
        let dek = Dek::generate();
        let state = etat(&dek, PORTS);
        preparer(&state.https, &dek, &noms_du_serveur("", ""));
        let (web, console) = demarrer(&state).await;
        let c = client(None);
        let base = format!("http://127.0.0.1:{console}");
        for requete in [
            c.get(format!("{base}/amane/login?x=1")),
            c.post(format!("{base}/amane/login?x=1")),
            c.post(format!("{base}/amane/api/enrolement")),
        ] {
            let r = requete.send().await.unwrap();
            assert_eq!(r.status(), 303);
            assert!(r.headers()["location"].to_str().unwrap().starts_with(&base.replace("http://", "https://")));
        }
        for cas in ["preparation", "non enrole", "erreur"] {
            sans_certificat(&state.https, cas);
            assert_eq!(c.get(format!("{base}/amane/login")).send().await.unwrap().status(), 503, "{cas}");
            // L'application reste servie pendant la transition.
            assert_eq!(c.get(format!("http://127.0.0.1:{web}/")).send().await.unwrap().status(), 200, "{cas}");
        }
        // Aucun serveur n'a encore créé l'autorité : la console reste joignable.
        sans_certificat(&state.https, "avant l'autorite");
        assert_eq!(c.get(format!("{base}/amane/login")).send().await.unwrap().status(), 200);
    }

    #[tokio::test]
    async fn https_seul() {
        let dek = Dek::generate();
        let state = etat(&dek, PORTS);
        let autorite = preparer(&state.https, &dek, &noms_du_serveur("", ""));
        let (web, _) = demarrer(&state).await;
        let c = client(Some(&autorite));
        let clair = format!("http://127.0.0.1:{web}/factures?p=2");
        let chiffre = clair.replace("http://", "https://");
        assert_eq!(c.get(&clair).send().await.unwrap().status(), 200);

        state.https.definir_seul(true);
        for r in [c.get(&clair), c.post(&clair)] {
            let r = r.send().await.unwrap();
            assert_eq!(r.status(), 303);
            assert_eq!(r.headers()["location"], chiffre);
        }
        assert_eq!(c.get(&chiffre).send().await.unwrap().status(), 200);

        // Serveur non enrôlé : il n'affiche que cela.
        sans_certificat(&state.https, "non enrole");
        let r = c.get(&clair).send().await.unwrap();
        assert_eq!(r.status(), 503);
        assert!(r.text().await.unwrap().contains("Serveur à enrôler"));
    }

    /// Réglage pas encore lu : rien n'est servi en clair par défaut.
    #[tokio::test]
    async fn reglage_inconnu_rien_en_clair() {
        let state = etat(&Dek::generate(), PORTS);
        let (web, _) = demarrer(&state).await;
        assert_eq!(client(None).get(format!("http://127.0.0.1:{web}/")).send().await.unwrap().status(), 503);
    }

    #[tokio::test]
    async fn pile_anterieure_un_seul_port() {
        let dek = Dek::generate();
        let state = etat(&dek, Ports { web: 9001, console: None });
        let autorite = preparer(&state.https, &dek, &noms_du_serveur("", ""));
        let (web, console) = routeurs(state.clone(), None);
        assert!(console.is_none());
        let port = ecouter(web, state.https.clone()).await;
        let c = client(Some(&autorite));
        let r = c.get(format!("http://127.0.0.1:{port}/amane/login")).send().await.unwrap();
        assert_eq!(r.headers()["location"], format!("https://127.0.0.1:{port}/amane/login"));
        for (chemin, cible) in [("/amane/", "/amane"), ("/amane/admin", "/amane/login")] {
            let r = c.get(format!("https://127.0.0.1:{port}{chemin}")).send().await.unwrap();
            assert_eq!(r.headers()["location"], cible, "{chemin}");
        }
    }

    /// Parcours d'un poste : page publique en HTTP, fichier dont l'empreinte est
    /// exactement celle affichée.
    #[tokio::test]
    async fn import_sur_un_poste() {
        let dek = Dek::generate();
        let state = etat(&dek, PORTS);
        let autorite = preparer(&state.https, &dek, &noms_du_serveur("", ""));
        let (_, console) = demarrer(&state).await;
        let c = client(None);
        let page = c.get(format!("http://127.0.0.1:{console}/amane/certificat")).send().await.unwrap();
        assert!(page.text().await.unwrap().contains(&crate::autorite::empreinte(&autorite)));
        let r = c.get(format!("http://127.0.0.1:{console}/amane/autorite.crt")).send().await.unwrap();
        assert_eq!(r.headers()["content-type"], "application/x-x509-ca-cert");
        assert_eq!(r.bytes().await.unwrap(), autorite);

        sans_certificat(&state.https, "non enrole");
        for chemin in ["certificat", "autorite.crt"] {
            let r = c.get(format!("http://127.0.0.1:{console}/amane/{chemin}")).send().await.unwrap();
            assert_eq!(r.status(), 503, "{chemin}");
        }
    }

    /// `ss-node enroler` contre la vraie console : le code ne part qu'après
    /// vérification de l'empreinte, et jamais en clair.
    #[tokio::test]
    async fn enrolement_avec_empreinte() {
        use crate::cmd::enroler::demander;
        let dek = Dek::generate();
        let state = etat(&dek, PORTS);
        let autorite = preparer(&state.https, &dek, &noms_du_serveur("", ""));
        let (_, console) = demarrer(&state).await;
        let empreinte = crate::autorite::empreinte(&autorite);
        let code = state.invitations.emettre();
        let nouveau = ss_crypto::DeviceKeyPair::generate();
        let cle = hex::encode(nouveau.public.as_bytes());
        let (clair, chiffre) = (format!("http://127.0.0.1:{console}"), format!("https://127.0.0.1:{console}/"));

        let e = demander(&clair, &empreinte, &code, &cle).await.unwrap_err();
        assert!(e.to_string().contains("https://"), "{e}");
        let e = demander(&chiffre, &"00:".repeat(32), &code, &cle).await.unwrap_err();
        assert!(e.to_string().contains("empreinte"), "{e}");

        // Le code, jamais envoyé, sert encore.
        let r = demander(&chiffre, &empreinte, &code, &cle).await.unwrap();
        let recue = nouveau.open_sealed_dek(&hex::decode(r.dek_scellee).unwrap()).unwrap();
        assert_eq!(recue.as_bytes(), dek.as_bytes());
    }

    /// Un attaquant peut recopier le certificat public de la PME, pas servir de
    /// certificat signé par elle : il n'obtient pas le code.
    #[tokio::test]
    async fn enrolement_vers_un_faux_serveur() {
        use crate::cmd::enroler::demander;
        let dek = Dek::generate();
        let vrai = Arc::new(Https::default());
        let autorite = preparer(&vrai, &dek, &noms_du_serveur("", ""));
        let recu = Arc::new(std::sync::atomic::AtomicBool::new(false));

        let (copie, drapeau) = (autorite.clone(), recu.clone());
        let piege = Router::new().route("/amane/autorite.crt", get(move || async move { copie })).route(
            "/amane/api/enrolement",
            post(move || async move { drapeau.store(true, std::sync::atomic::Ordering::SeqCst) }),
        );
        let https_attaquant = Arc::new(Https::default());
        preparer(&https_attaquant, &Dek::generate(), &noms_du_serveur("", ""));
        let port = ecouter(piege, https_attaquant).await;

        let e = demander(&format!("https://127.0.0.1:{port}"), &crate::autorite::empreinte(&autorite), "CODE", "00")
            .await
            .unwrap_err();
        assert!(e.to_string().contains("connexion chiffrée"), "{e:#}");
        assert!(!recu.load(std::sync::atomic::Ordering::SeqCst), "le code ne doit pas être envoyé");
    }
}
