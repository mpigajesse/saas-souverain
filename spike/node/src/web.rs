use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::{
    extract::{Request, State},
    middleware::{self, Next},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
    Router,
};
use sqlx::PgPool;
use uuid::Uuid;

use crate::auth::{self, AppState};
use crate::application::{relayer, Application};
use crate::auth::routes as auth_routes;

// ── Auth middleware ───────────────────────────────────────────────────────────

async fn auth_middleware(
    State(state): State<Arc<AppState>>,
    mut req: Request,
    next: Next,
) -> Response {
    if let Some(user) = resolve_user(&state, req.headers()).await {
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
    match resolve_user(&state, req.headers()).await {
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
    headers: &axum::http::HeaderMap,
) -> Option<crate::auth::User> {
    let cookies = headers
        .get(axum::http::header::COOKIE)?
        .to_str()
        .ok()?;
    let session_id: Uuid = cookies
        .split(';')
        .find_map(|part| part.trim().strip_prefix("ss_session=").map(str::trim))
        .and_then(|v| v.parse().ok())?;
    auth::get_session_user(&state.pool, session_id).await
}

// ── Router ────────────────────────────────────────────────────────────────────

/// Sert la console du nœud sous `/amane` et, si une application est hébergée,
/// relaie tout le reste vers elle : l'utilisateur retrouve l'interface de
/// l'application telle que son éditeur l'a conçue (refonte V3, étape 3).
pub async fn serve(
    port: u16,
    node_id: Uuid,
    pool: PgPool,
    tenant_name: String,
    application: Option<Arc<Application>>,
    dek: Option<Arc<ss_crypto::Dek>>,
    relais: Option<crate::recuperation::Relais>,
) {
    let state = Arc::new(AppState {
        pool,
        node_id,
        tenant_name,
        web_port: port,
        dek,
        invitations: Arc::new(crate::enrolement::Invitations::default()),
        echecs_enrolement_par_ip: Arc::new(Mutex::new(HashMap::new())),
        relais,
    });

    // Public routes — no auth required
    let public_routes = Router::new()
        .route("/login", get(auth_routes::login_page).post(auth_routes::login_post))
        // Authentifié par le code d'enrôlement à usage unique (étape 4).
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

    let console: Router = public_routes
        .merge(user_routes)
        .merge(admin_routes)
        .with_state(state);

    let racine = Router::new().nest("/amane", console);
    let app = match application {
        Some(application) => racine.fallback(move |req: Request| {
            let application = application.clone();
            async move { relayer(&application, req).await }
        }),
        None => racine.route("/", get(|| async { Redirect::to("/amane") })),
    };

    let addr = format!("0.0.0.0:{}", port);
    let listener = match tokio::net::TcpListener::bind(&addr).await {
        Ok(l) => {
            println!("  Web      : interface disponible sur http://0.0.0.0:{}", port);
            l
        }
        Err(e) => {
            println!("  Web      : impossible de démarrer sur :{} — {}", port, e);
            return;
        }
    };

    let app = app.into_make_service_with_connect_info::<std::net::SocketAddr>();
    if let Err(e) = axum::serve(listener, app).await {
        println!("  Web      : erreur serveur — {}", e);
    }
}
