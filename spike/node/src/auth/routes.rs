use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::{
    extract::{ConnectInfo, Extension, Path, State},
    http::{header, HeaderMap},
    response::{Html, IntoResponse, Redirect, Response},
    Form,
};
use serde::Deserialize;
use uuid::Uuid;

use super::{AppState, User};
use crate::ecoute::Canal;

// ── HTML escaping ─────────────────────────────────────────────────────────────

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn esc_opt(s: &Option<String>) -> String {
    s.as_deref().map(esc).unwrap_or_default()
}

// ── CSS ───────────────────────────────────────────────────────────────────────

const CSS: &str = r#"
*,*::before,*::after{box-sizing:border-box;margin:0;padding:0}
:root{--cr:#A01520;--go:#C9A84C;--bg:#F4F4F6;--card:#fff;--tx:#1A1A1A;--mu:#6B7280;--bd:#E5E7EB;--sb:#161618;--sb2:#222224}
body{font-family:-apple-system,BlinkMacSystemFont,"Segoe UI",Roboto,sans-serif;background:var(--bg);color:var(--tx);display:flex;min-height:100vh}

/* ── Sidebar ── */
.sidebar{width:240px;min-height:100vh;background:var(--sb);display:flex;flex-direction:column;position:fixed;left:0;top:0;bottom:0;z-index:200}
.sb-brand{padding:20px 18px 16px;border-bottom:1px solid rgba(255,255,255,.07);display:flex;align-items:center;gap:10px}
.sb-sq{width:34px;height:34px;background:var(--cr);border-radius:8px;display:flex;align-items:center;justify-content:center;color:#fff;font-weight:900;font-size:.95rem;flex-shrink:0}
.sb-name{color:#fff;font-weight:700;font-size:.9rem;line-height:1.2}
.sb-sub{color:var(--go);font-size:.68rem;margin-top:1px}
.sb-section{padding:18px 12px 6px;font-size:.65rem;font-weight:700;text-transform:uppercase;letter-spacing:.1em;color:rgba(255,255,255,.3)}
.sb-nav{display:flex;flex-direction:column;gap:2px;padding:0 10px}
.sb-nav a{display:flex;align-items:center;gap:10px;color:rgba(255,255,255,.55);text-decoration:none;font-size:.85rem;padding:9px 10px;border-radius:8px;transition:all .15s;font-weight:500}
.sb-nav a:hover{color:#fff;background:rgba(255,255,255,.07)}
.sb-nav a.active{color:#fff;background:var(--cr)}
.sb-nav a svg{flex-shrink:0;opacity:.8}
.sb-nav a.active svg{opacity:1}
.sb-footer{margin-top:auto;padding:14px 16px;border-top:1px solid rgba(255,255,255,.07)}
.sb-user{font-size:.75rem;color:rgba(255,255,255,.55);margin-bottom:8px;line-height:1.5}
.sb-user strong{color:#fff;display:block;font-size:.82rem}
.sb-role{display:inline-block;padding:2px 8px;border-radius:20px;font-size:.65rem;font-weight:700;margin-bottom:6px}
.sb-role.admin{background:rgba(201,168,76,.15);color:var(--go)}
.sb-role.employee{background:rgba(255,255,255,.07);color:rgba(255,255,255,.4)}
.btn-logout{background:rgba(255,255,255,.07);border:1px solid rgba(255,255,255,.1);color:rgba(255,255,255,.5);border-radius:6px;padding:5px 12px;font-size:.75rem;cursor:pointer;font-family:inherit;width:100%;transition:all .15s}
.btn-logout:hover{background:rgba(160,21,32,.4);border-color:rgba(160,21,32,.6);color:#fff}
.sb-dot{display:inline-block;width:6px;height:6px;background:#22C55E;border-radius:50%;margin-right:5px;animation:pulse 2s infinite}
@keyframes pulse{0%,100%{opacity:1}50%{opacity:.3}}

/* ── Main ── */
.main{margin-left:240px;flex:1;min-height:100vh;display:flex;flex-direction:column}
.topbar{background:var(--card);border-bottom:1px solid var(--bd);padding:0 32px;height:56px;display:flex;align-items:center;justify-content:space-between;position:sticky;top:0;z-index:100}
.topbar-title{font-size:1rem;font-weight:700}
.topbar-right{display:flex;align-items:center;gap:10px;font-size:.78rem;color:var(--mu)}
.container{padding:28px 32px;flex:1}

/* ── Typography ── */
.page-title{font-size:1.35rem;font-weight:800;margin-bottom:4px}
.page-sub{color:var(--mu);font-size:.875rem;margin-bottom:24px}
.row-split{display:flex;align-items:center;justify-content:space-between;margin-bottom:24px}

/* ── Stats ── */
.stats{display:grid;grid-template-columns:repeat(3,1fr);gap:16px;margin-bottom:24px}
.stats-2{grid-template-columns:repeat(2,1fr)}
.sc{background:var(--card);border:1px solid var(--bd);border-radius:12px;padding:18px 22px}
.sl{font-size:.7rem;font-weight:700;text-transform:uppercase;letter-spacing:.07em;color:var(--mu);margin-bottom:8px}
.sv{font-size:1.9rem;font-weight:800}
.sv.danger{color:var(--cr)}
.sv.ok-val{color:#059669}

/* ── Panel ── */
.panel{background:var(--card);border:1px solid var(--bd);border-radius:12px;margin-bottom:20px;overflow:hidden}
.ph{padding:14px 20px;border-bottom:1px solid var(--bd);display:flex;align-items:center;justify-content:space-between}
.pt{font-weight:700;font-size:.9rem}

/* ── Table ── */
table{width:100%;border-collapse:collapse}
th{text-align:left;padding:9px 16px;font-size:.7rem;font-weight:700;text-transform:uppercase;letter-spacing:.05em;color:var(--mu);background:#F9FAFB;border-bottom:1px solid var(--bd)}
td{padding:11px 16px;font-size:.855rem;border-bottom:1px solid var(--bd);vertical-align:middle}
tr:last-child td{border-bottom:none}
tbody tr:hover td{background:#F9FAFB}
.mono{font-family:monospace;font-size:.8rem}

/* ── Badges ── */
.badge{display:inline-flex;align-items:center;border-radius:20px;padding:2px 10px;font-size:.7rem;font-weight:700}
.ok{background:#D1FAE5;color:#065F46}
.alerte{background:#FEE2E2;color:#991B1B}
.badge-admin{background:rgba(201,168,76,.15);color:#92600A}
.badge-emp{background:#F3F4F6;color:#4B5563}
.badge-off{background:#FEF2F2;color:#991B1B}

/* ── Buttons ── */
.btn{display:inline-flex;align-items:center;gap:6px;border:none;border-radius:8px;padding:8px 16px;font-size:.85rem;font-weight:600;cursor:pointer;text-decoration:none;transition:all .15s;font-family:inherit}
.btn-p{background:var(--cr);color:#fff}
.btn-p:hover{background:#8B1119;color:#fff}
.btn-sm{padding:4px 10px;font-size:.76rem}
.btn-g{background:transparent;border:1px solid var(--bd);color:var(--mu)}
.btn-g:hover{border-color:var(--tx);color:var(--tx)}
.btn-d{background:#FEE2E2;color:#991B1B;border:1px solid #FECACA}
.btn-d:hover{background:#FECACA}
.btn-y{background:#FEF3C7;color:#92400E;border:1px solid #FCD34D}
.btn-y:hover{background:#FCD34D}

/* ── Forms ── */
.form-grid{display:grid;grid-template-columns:1fr 1fr;gap:16px}
.fg{display:flex;flex-direction:column;gap:6px}
.full{grid-column:1/-1}
label{font-size:.81rem;font-weight:600}
input,select,textarea{border:1px solid var(--bd);border-radius:8px;padding:8px 12px;font-size:.875rem;font-family:inherit;width:100%;background:#fff;transition:border-color .15s}
input:focus,select:focus,textarea:focus{outline:none;border-color:var(--cr);box-shadow:0 0 0 3px rgba(160,21,32,.1)}
textarea{min-height:72px;resize:vertical}
.fa{display:flex;gap:10px;margin-top:8px}

/* ── Cluster status ── */
.cluster-card{background:var(--card);border:1px solid var(--bd);border-radius:12px;padding:20px 24px;margin-bottom:20px}
.cluster-role{display:flex;align-items:center;gap:12px;margin-bottom:14px}
.role-badge{padding:4px 14px;border-radius:20px;font-size:.8rem;font-weight:700}
.role-primary{background:#D1FAE5;color:#065F46}
.role-standby{background:#FEF3C7;color:#92400E}
.cluster-detail{font-size:.82rem;color:var(--mu);line-height:1.8}
.cluster-detail strong{color:var(--tx)}

/* ── Misc ── */
.empty{text-align:center;padding:36px 24px;color:var(--mu);font-size:.875rem}
.alert-bar{background:#FEF3C7;border:1px solid #FCD34D;border-radius:10px;padding:11px 16px;font-size:.84rem;color:#92400E;margin-bottom:18px;display:flex;align-items:center;gap:8px}
.success-bar{background:#D1FAE5;border:1px solid #6EE7B7;border-radius:10px;padding:11px 16px;font-size:.84rem;color:#065F46;margin-bottom:18px}
.err-bar{background:#FEE2E2;border:1px solid #FECACA;border-radius:10px;padding:11px 16px;font-size:.84rem;color:#991B1B;margin-bottom:18px}

/* ── Login page ── */
body.login-body{display:flex;align-items:center;justify-content:center;min-height:100vh;background:var(--bg)}
.login-card{background:var(--card);border:1px solid var(--bd);border-radius:16px;padding:36px;width:100%;max-width:380px;box-shadow:0 4px 24px rgba(0,0,0,.07)}
.login-logo{display:flex;align-items:center;gap:12px;margin-bottom:28px}
.login-name{font-weight:800;font-size:1.05rem;color:var(--tx)}
.login-sub{font-size:.72rem;color:var(--go);margin-top:1px}
.login-card .fg{margin-bottom:14px}
.login-err{background:#FEE2E2;border:1px solid #FECACA;border-radius:8px;padding:9px 14px;font-size:.82rem;color:#991B1B;margin-bottom:12px}

/* ── Responsive ── */
@media(max-width:900px){.sidebar{width:200px}.main{margin-left:200px}.container{padding:20px 18px}}
@media(max-width:640px){.sidebar{display:none}.main{margin-left:0}.stats{grid-template-columns:1fr}.form-grid{grid-template-columns:1fr}}
"#;

// ── Shared layout ─────────────────────────────────────────────────────────────

pub(crate) fn layout(title: &str, active: &str, user: &User, tenant: &str, content: &str) -> String {
    let is_admin = user.role == "admin";
    let tenant_esc = esc(tenant);
    let initial = tenant_esc.chars().next().unwrap_or('P').to_uppercase().to_string();
    let username = esc(&user.full_name);
    let role_label = if is_admin { "Administrateur" } else { "Employé" };
    let role_class = if is_admin { "admin" } else { "employee" };

    let da = if active == "accueil" { "active" } else { "" };
    let ca = if active == "cluster" { "active" } else { "" };
    let ua = if active == "utilisateurs" { "active" } else { "" };
    let ea = if active == "enrolement" { "active" } else { "" };
    let ra = if active == "recuperation" { "active" } else { "" };
    let ha = if active == "https" { "active" } else { "" };

    let admin_section = if is_admin {
        format!(
            r#"
  <div class="sb-section">Administration</div>
  <nav class="sb-nav">
    <a href="/amane/admin" class="{ca}">
      <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
        <circle cx="12" cy="12" r="3"/><path d="M12 1v2M12 21v2M4.22 4.22l1.42 1.42M18.36 18.36l1.42 1.42M1 12h2M21 12h2M4.22 19.78l1.42-1.42M18.36 5.64l1.42-1.42"/>
      </svg>
      Cluster
    </a>
    <a href="/amane/admin/utilisateurs" class="{ua}">
      <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
        <path d="M17 21v-2a4 4 0 0 0-4-4H5a4 4 0 0 0-4 4v2"/><circle cx="9" cy="7" r="4"/><path d="M23 21v-2a4 4 0 0 0-3-3.87"/><path d="M16 3.13a4 4 0 0 1 0 7.75"/>
      </svg>
      Utilisateurs
    </a>
    <a href="/amane/admin/enrolement" class="{ea}">
      <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
        <rect x="3" y="11" width="18" height="11" rx="2"/><path d="M7 11V7a5 5 0 0 1 10 0v4"/>
      </svg>
      Enrôlement
    </a>
    <a href="/amane/admin/recuperation" class="{ra}">
      <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
        <path d="M21 2l-2 2m-7.61 7.61a5.5 5.5 0 1 1-7.78 7.78 5.5 5.5 0 0 1 7.78-7.78zm0 0L15.5 7.5m0 0l3 3L22 7l-3-3m-3.5 3.5L19 4"/>
      </svg>
      Récupération
    </a>
    <a href="/amane/admin/https" class="{ha}">
      <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
        <path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z"/>
      </svg>
      HTTPS
    </a>
  </nav>"#,
            ca = ca,
            ua = ua,
            ea = ea,
            ra = ra,
            ha = ha,
        )
    } else {
        String::new()
    };

    format!(
        r#"<!DOCTYPE html>
<html lang="fr">
<head>
<meta charset="UTF-8">
<meta name="viewport" content="width=device-width,initial-scale=1.0">
<title>{title} — {tenant_esc}</title>
<style>{CSS}</style>
</head>
<body>

<aside class="sidebar">
  <div class="sb-brand">
    <div class="sb-sq">{initial}</div>
    <div>
      <div class="sb-name">{tenant_esc}</div>
      <div class="sb-sub">Nœud AMANE</div>
    </div>
  </div>

  <div class="sb-section">Application</div>
  <nav class="sb-nav">
    <a href="/amane" class="{da}">
      <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
        <rect x="3" y="3" width="7" height="7"/><rect x="14" y="3" width="7" height="7"/>
        <rect x="3" y="14" width="7" height="7"/><rect x="14" y="14" width="7" height="7"/>
      </svg>
      Application hébergée
    </a>
  </nav>
{admin_section}
  <div class="sb-footer">
    <div class="sb-user">
      <strong>{username}</strong>
      <span class="sb-role {role_class}">{role_label}</span>
    </div>
    <form method="post" action="/amane/logout">
      <button type="submit" class="btn-logout">Déconnexion</button>
    </form>
  </div>
</aside>

<div class="main">
  <div class="topbar">
    <span class="topbar-title">{title}</span>
    <div class="topbar-right"><span class="sb-dot"></span>{tenant_esc}</div>
  </div>
  <div class="container">
{content}
  </div>
</div>

</body>
</html>"#
    )
}

// ── Standby detection ─────────────────────────────────────────────────────────

async fn primary_web_url(state: &Arc<AppState>) -> Option<String> {
    let host: Option<String> = sqlx::query_scalar(
        "SELECT sender_host FROM pg_stat_wal_receiver LIMIT 1",
    )
    .fetch_optional(&state.pool)
    .await
    .ok()
    .flatten();
    let schema = if state.https.pret() { "https" } else { "http" };
    host.map(|h| format!("{schema}://{h}:{}/amane/login", state.ports.de_la_console()))
}

fn standby_html(tenant: &str, primary_url: Option<&str>) -> String {
    let tenant_esc = esc(tenant);
    let initial = tenant_esc.chars().next().unwrap_or('P').to_uppercase().to_string();
    let btn = match primary_url {
        Some(url) => format!(
            r#"<a href="{url}" class="btn btn-p" style="width:100%;justify-content:center;margin-top:8px">
              Accéder au nœud primaire →
            </a>"#,
            url = esc(url)
        ),
        None => String::new(),
    };
    format!(
        r#"<!DOCTYPE html>
<html lang="fr">
<head>
<meta charset="UTF-8">
<meta name="viewport" content="width=device-width,initial-scale=1.0">
<title>Nœud secondaire — {tenant_esc}</title>
<style>{CSS}</style>
</head>
<body class="login-body">
<div class="login-card" style="max-width:420px;text-align:center">
  <div class="login-logo" style="justify-content:center;margin-bottom:20px">
    <div class="sb-sq">{initial}</div>
    <div>
      <div class="login-name">{tenant_esc}</div>
      <div class="login-sub">Nœud secondaire</div>
    </div>
  </div>
  <div class="alert-bar" style="text-align:left;margin-bottom:16px">
    ⚠️ Ce nœud est en mode <strong>standby</strong> (lecture seule).
  </div>
  <p style="font-size:.875rem;color:#4B5563;line-height:1.6;margin-bottom:4px">
    La connexion et les opérations d'écriture sont réservées au nœud primaire.
    Ce nœud prend le relais automatiquement en cas de panne.
  </p>
  {btn}
</div>
</body>
</html>"#
    )
}

// ── Login ─────────────────────────────────────────────────────────────────────

pub async fn login_page(State(state): State<Arc<AppState>>) -> Html<String> {
    let is_standby = sqlx::query_scalar::<_, bool>("SELECT pg_is_in_recovery()")
        .fetch_one(&state.pool)
        .await
        .unwrap_or(false);
    if is_standby {
        let url = primary_web_url(&state).await;
        return Html(standby_html(&state.tenant_name, url.as_deref()));
    }
    Html(login_html(&state.tenant_name, None))
}

fn login_html(tenant: &str, error: Option<&str>) -> String {
    let tenant_esc = esc(tenant);
    let initial = tenant_esc.chars().next().unwrap_or('P').to_uppercase().to_string();
    let err_block = match error {
        Some(msg) => format!(r#"<div class="login-err">⚠️ {}</div>"#, esc(msg)),
        None => String::new(),
    };
    format!(
        r#"<!DOCTYPE html>
<html lang="fr">
<head>
<meta charset="UTF-8">
<meta name="viewport" content="width=device-width,initial-scale=1.0">
<title>Connexion — {tenant_esc}</title>
<style>{CSS}</style>
</head>
<body class="login-body">
<div class="login-card">
  <div class="login-logo">
    <div class="sb-sq">{initial}</div>
    <div>
      <div class="login-name">{tenant_esc}</div>
      <div class="login-sub">Gestion PME</div>
    </div>
  </div>
  {err_block}
  <form method="post" action="/amane/login">
    <div class="fg">
      <label for="username">Identifiant</label>
      <input id="username" name="username" required autocomplete="username" placeholder="Votre identifiant">
    </div>
    <div class="fg">
      <label for="password">Mot de passe</label>
      <input id="password" name="password" type="password" required autocomplete="current-password" placeholder="••••••••">
    </div>
    <div class="fa" style="margin-top:4px">
      <button type="submit" class="btn btn-p" style="width:100%;justify-content:center">Se connecter</button>
    </div>
  </form>
</div>
</body>
</html>"#
    )
}

#[derive(Deserialize)]
pub struct LoginForm {
    pub username: String,
    pub password: String,
}

pub async fn login_post(
    State(state): State<Arc<AppState>>,
    Extension(canal): Extension<Canal>,
    Form(f): Form<LoginForm>,
) -> Response {
    let is_standby = sqlx::query_scalar::<_, bool>("SELECT pg_is_in_recovery()")
        .fetch_one(&state.pool)
        .await
        .unwrap_or(false);
    if is_standby {
        let url = primary_web_url(&state).await;
        return Html(standby_html(&state.tenant_name, url.as_deref())).into_response();
    }

    let username = f.username.trim();
    let password = f.password.as_str();

    match super::authenticate(&state.pool, username, password).await {
        Some(user) => {
            // Garde-fou (ADR-010) : à sa première connexion, l'administrateur
            // est envoyé sur la récupération, qu'il configure ou reporte.
            let redirect_to = if user.role != "admin" {
                "/amane"
            } else if matches!(crate::recuperation::etat(&state.pool).await, Ok(crate::recuperation::Etat::NonConfiguree)) {
                "/amane/admin/recuperation"
            } else {
                "/amane/admin"
            };
            match super::create_session(&state.pool, user.id, canal).await {
                Ok(sid) => (
                    [(header::SET_COOKIE, super::session_cookie_set(sid, canal))],
                    Redirect::to(redirect_to),
                )
                    .into_response(),
                Err(_) => Html(login_html(
                    &state.tenant_name,
                    Some("Erreur interne — réessayez."),
                ))
                .into_response(),
            }
        }
        None => Html(login_html(
            &state.tenant_name,
            Some("Identifiant ou mot de passe incorrect."),
        ))
        .into_response(),
    }
}

// Logout is served from the authenticated routes group (auth middleware must pass first).
// On expired session the middleware already redirects to /login, so no special case needed.
pub async fn logout(
    State(state): State<Arc<AppState>>,
    Extension(canal): Extension<Canal>,
    Extension(user): Extension<User>,
) -> Response {
    // Delete all sessions for this user (logs out all devices)
    let _ = sqlx::query("DELETE FROM sessions WHERE user_id = $1")
        .bind(user.id)
        .execute(&state.pool)
        .await;

    (
        [(header::SET_COOKIE, super::session_cookie_clear(canal))],
        Redirect::to("/amane/login"),
    )
        .into_response()
}

// ── HTTPS du cluster (S3d, ADR-014) ───────────────────────────────────────────

/// Page publique d'import de l'autorité sur un poste. Servie aussi en HTTP, elle
/// est falsifiable : c'est la comparaison de l'empreinte qui fait foi.
pub async fn certificat_page(State(state): State<Arc<AppState>>) -> Response {
    let Some(autorite) = state.https.autorite() else {
        return autorite_indisponible();
    };
    let tenant = esc(&state.tenant_name);
    let empreinte = crate::autorite::empreinte(&autorite);
    Html(format!(
        r#"<!DOCTYPE html>
<html lang="fr"><head><meta charset="UTF-8"><meta name="viewport" content="width=device-width,initial-scale=1.0">
<title>Connexion chiffrée — {tenant}</title>
<style>{CSS}
body{{display:block;padding:32px 18px}}
.imp{{max-width:760px;margin:0 auto}} .imp h2{{font-size:1rem;margin:0 0 8px}} .imp li{{margin:6px 0 6px 20px;line-height:1.55}}
.imp pre{{background:#F3F4F6;padding:10px 12px;border-radius:8px;white-space:pre-wrap;word-break:break-all;margin:6px 0}}</style></head>
<body><div class="imp">
<div class="page-title">Activer la connexion chiffrée sur ce poste</div>
<div class="page-sub">{tenant} — à faire une seule fois par poste</div>

<div class="cluster-card"><h2>1. Télécharger le certificat</h2>
<a class="btn btn-p" href="/amane/autorite.crt">Télécharger autorite-amane.crt</a></div>

<div class="cluster-card"><h2>2. Vérifier son empreinte — ne sautez pas cette étape</h2>
<p>Demandez l'empreinte à votre administrateur, qui la lit dans sa console ou sur le serveur
  (<span class="mono">docker exec ss-node ss-node autorite</span>). Elle doit être identique à :</p>
<pre class="mono">{empreinte}</pre>
<p>Sous Windows, celle du fichier téléchargé s'affiche avec :</p>
<pre class="mono">certutil -hashfile autorite-amane.crt SHA256</pre>
<p><strong>Si elles diffèrent, n'installez pas le certificat</strong> et prévenez l'administrateur.</p></div>

<div class="cluster-card"><h2>3. L'installer</h2><ul>
<li><strong>Windows</strong> (Edge, Chrome, Firefox), dans une invite de commandes administrateur :
  <pre class="mono">certutil -addstore Root autorite-amane.crt</pre></li>
<li><strong>Parc avec un domaine Windows</strong> : stratégie de groupe, Configuration ordinateur › Paramètres Windows ›
  Paramètres de sécurité › Stratégies de clé publique › Autorités de certification racines de confiance.</li>
<li><strong>macOS</strong> : ouvrir le fichier, l'ajouter au trousseau Système, puis le régler sur « Toujours approuver ».</li>
<li><strong>Linux</strong> : dans le navigateur, Paramètres › Certificats › Autorités › Importer.</li>
<li><strong>Android</strong> : Paramètres › Sécurité › Installer un certificat › Certificat CA.</li>
<li><strong>iPhone, iPad</strong> : installer le profil, puis Réglages › Général › Informations ›
  Réglages de confiance des certificats.</li>
</ul></div>

<div class="cluster-card"><h2>4. Changer ses favoris</h2>
<p>Rouvrez le navigateur et remplacez <span class="mono">http://</span> par <span class="mono">https://</span> dans l'adresse
  de l'application. Aucune alerte ne doit s'afficher.</p>
<p style="margin-top:8px;color:var(--mu);font-size:.83rem">Utilisez l'adresse IP du serveur ou
  <span class="mono">nom-du-serveur.local</span>. Ce certificat ne vaut que pour le réseau local : il ne permet
  d'imiter aucun site d'Internet.</p></div>
</div></body></html>"#
    ))
    .into_response()
}

/// Certificat public au format DER : son empreinte SHA-256 est celle du fichier.
pub async fn certificat_telecharger(State(state): State<Arc<AppState>>) -> Response {
    match state.https.autorite() {
        Some(autorite) => (
            [
                (header::CONTENT_TYPE, "application/x-x509-ca-cert"),
                (header::CONTENT_DISPOSITION, "attachment; filename=\"autorite-amane.crt\""),
            ],
            autorite,
        )
            .into_response(),
        None => autorite_indisponible(),
    }
}

fn autorite_indisponible() -> Response {
    (
        axum::http::StatusCode::SERVICE_UNAVAILABLE,
        Html(
            "<!DOCTYPE html><meta charset=\"UTF-8\"><p>Certificat indisponible sur ce serveur : \
             ouvrez cette page sur un serveur enrôlé.</p>",
        ),
    )
        .into_response()
}

async fn page_https(state: &AppState, erreur: Option<&str>) -> String {
    let erreur = erreur.map(|e| format!(r#"<div class="err-bar">{}</div>"#, esc(e))).unwrap_or_default();
    let (adresse, empreinte) = adresse_et_empreinte(state);
    let (statut, formulaire) = match crate::autorite::https_seul(&state.pool).await {
        Err(_) => ("<p>Réglage illisible : la base ne répond pas.</p>".to_string(), ""),
        Ok(Some((par, le))) => (
            format!(
                r#"<p style="color:#065F46;font-weight:700">✓ HTTPS seul, activé le {} par {}</p>
<p style="margin-top:8px">Une adresse en <span class="mono">http://</span> est renvoyée vers <span class="mono">https://</span>.
  Un serveur non enrôlé n'affiche que « Serveur à enrôler ».</p>"#,
                le.format("%d/%m/%Y"),
                esc(&par)
            ),
            r#"<form method="post" action="/amane/admin/https" style="margin-top:14px">
  <input type="hidden" name="seul" value="non">
  <button type="submit" class="btn btn-d">Accepter de nouveau HTTP</button></form>"#,
        ),
        Ok(None) => (
            r#"<p style="color:#92400E;font-weight:700">⚠ L'application répond encore en HTTP</p>
<p style="margin-top:8px">Les données et les mots de passe des employés qui l'utilisent en <span class="mono">http://</span>
  sont lisibles sur le réseau. Activez « HTTPS seul » quand <strong>tous les postes</strong> ont importé le certificat :
  les autres verraient une alerte de sécurité.</p>"#
                .to_string(),
            r#"<form method="post" action="/amane/admin/https" style="margin-top:14px">
  <input type="hidden" name="seul" value="oui">
  <label style="display:flex;gap:8px;align-items:center;margin-bottom:12px;font-weight:400">
    <input type="checkbox" required style="width:auto"> Tous les postes ont importé le certificat, et tous les serveurs sont enrôlés</label>
  <button type="submit" class="btn btn-p">Activer HTTPS seul</button></form>"#,
        ),
    };
    format!(
        r#"<div class="page-title">HTTPS</div>
<div class="page-sub">Connexion chiffrée entre les postes et les serveurs de la PME</div>
{erreur}<div class="cluster-card">{statut}{formulaire}</div>
<div class="cluster-card"><div class="pt" style="margin-bottom:8px">Importer le certificat sur les postes</div>
<p>À ouvrir sur chaque poste :</p>
<p class="mono" style="margin:8px 0">http://{adresse}:{port}/amane/certificat</p>
<p>Empreinte à donner aux employés par un autre moyen que cette page (de vive voix, sur papier) :</p>
<pre class="mono" style="background:#F3F4F6;padding:12px;border-radius:8px;margin-top:8px;white-space:pre-wrap;word-break:break-all">{empreinte}</pre></div>"#,
        port = state.ports.de_la_console(),
    )
}

/// Adresse de ce serveur et empreinte de l'autorité, à recopier ailleurs.
fn adresse_et_empreinte(state: &AppState) -> (String, String) {
    (
        esc(&state.https.adresse().unwrap_or_else(|| "ADRESSE-DE-CE-SERVEUR".into())),
        state.https.autorite().map(|a| crate::autorite::empreinte(&a)).unwrap_or_default(),
    )
}

pub async fn https_page(State(state): State<Arc<AppState>>, Extension(user): Extension<User>) -> Html<String> {
    let content = page_https(&state, None).await;
    Html(layout("HTTPS", "https", &user, &state.tenant_name, &content))
}

#[derive(Deserialize)]
pub struct HttpsForm {
    pub seul: String,
}

pub async fn https_regler(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<User>,
    Form(f): Form<HttpsForm>,
) -> Response {
    let seul = match f.seul.as_str() {
        "oui" => true,
        "non" => false,
        _ => return Redirect::to("/amane/admin/https").into_response(),
    };
    let erreur = if seul && !state.https.pret() {
        Some("Ce serveur n'a pas de certificat : l'application deviendrait injoignable.".to_string())
    } else {
        crate::autorite::regler_https_seul(&state.pool, seul.then_some(user.username.as_str()))
            .await
            .err()
            .map(|e| format!("Réglage non enregistré : {e}"))
    };
    if let Some(e) = erreur {
        let content = page_https(&state, Some(&e)).await;
        return Html(layout("HTTPS", "https", &user, &state.tenant_name, &content)).into_response();
    }
    // Tout de suite ici ; en une minute au plus sur les autres serveurs.
    state.https.definir_seul(seul);
    println!("  HTTPS    : HTTPS seul {} par {}", if seul { "activé" } else { "désactivé" }, user.username);
    Redirect::to("/amane/admin/https").into_response()
}

// ── Enrôlement d'un serveur (étape 4) ─────────────────────────────────────────

fn page_enrolement(state: &AppState, code: Option<&str>) -> String {
    let (adresse, empreinte) = adresse_et_empreinte(state);
    let corps = match (&state.dek, code) {
        (None, _) => r#"<div class="empty">Cette machine ne détient pas la DEK du cluster : elle ne peut pas
  en enrôler une autre. Ouvrez cette page sur le premier serveur, ou sur un serveur déjà enrôlé.</div>"#
            .to_string(),
        (Some(_), None) => r#"<p style="margin-bottom:14px">Un serveur ajouté au cluster ne détient pas la DEK : il ne peut ni
  chiffrer ses journaux ni lire les sauvegardes. Générez un code à usage unique (valable 15 minutes),
  puis saisissez-le sur le nouveau serveur.</p>
<form method="post" action="/amane/admin/enrolement">
  <button type="submit" class="btn btn-p">Générer un code d'enrôlement</button>
</form>"#
            .to_string(),
        (Some(_), Some(c)) => format!(
            r#"<p>Code à usage unique, valable 15 minutes :</p>
<p class="mono" style="font-size:1.6rem;font-weight:800;letter-spacing:.08em;margin:12px 0">{code}</p>
<p>Sur le nouveau serveur, en administrateur :</p>
<pre class="mono" style="background:#F3F4F6;padding:12px;border-radius:8px;margin-top:8px;white-space:pre-wrap">docker exec ss-node ss-node enroler --depuis https://{adresse}:{port} --empreinte {empreinte} --code {code}
docker restart ss-node</pre>
<p style="margin-top:12px;color:var(--mu);font-size:.83rem">L'empreinte prouve au nouveau serveur qu'il parle bien à
  celui-ci. S'il la refuse, n'insistez pas : le code n'a pas été envoyé.</p>
<p style="margin-top:12px;color:var(--mu);font-size:.83rem">La DEK est scellée pour la clé publique du nouveau serveur :
  elle ne circule jamais en clair et lui seul peut l'ouvrir.</p>"#,
            code = esc(c),
            port = state.ports.de_la_console(),
        ),
    };
    format!(
        r#"<div class="page-title">Enrôlement</div>
<div class="page-sub">Transmettre la DEK du cluster à un nouveau serveur — opération humaine</div>
<div class="cluster-card">{corps}</div>"#
    )
}

pub async fn enrolement_page(State(state): State<Arc<AppState>>, Extension(user): Extension<User>) -> Html<String> {
    let content = page_enrolement(&state, None);
    Html(layout("Enrôlement", "enrolement", &user, &state.tenant_name, &content))
}

pub async fn enrolement_emettre(State(state): State<Arc<AppState>>, Extension(user): Extension<User>) -> Html<String> {
    let code = state.dek.as_ref().map(|_| state.invitations.emettre());
    if code.is_some() {
        println!("  Enrôlement : code émis par {}", user.username);
    }
    let content = page_enrolement(&state, code.as_deref());
    Html(layout("Enrôlement", "enrolement", &user, &state.tenant_name, &content))
}

/// Adresse retenue pour la limite d'échecs d'enrôlement : celle de la
/// connexion, jamais `X-Forwarded-For`. `ss-node` est joint directement
/// (`:9001`), sans proxy de confiance devant lui : l'en-tête vient du client,
/// qui contournerait la limite en le changeant à chaque essai (N-03).
fn ip_pour_limite(addr: SocketAddr, _entetes: &HeaderMap) -> IpAddr {
    addr.ip()
}

#[cfg(test)]
mod tests_limite_enrolement {
    use super::*;

    #[test]
    fn x_forwarded_for_ignore() {
        let addr: SocketAddr = "192.168.1.50:41000".parse().unwrap();
        let mut entetes = HeaderMap::new();
        entetes.insert("x-forwarded-for", "203.0.113.7".parse().unwrap());
        assert_eq!(ip_pour_limite(addr, &entetes), addr.ip());
        entetes.insert("x-forwarded-for", "10.9.9.9, 203.0.113.8".parse().unwrap());
        assert_eq!(ip_pour_limite(addr, &entetes), addr.ip());
    }
}

/// `POST /amane/api/enrolement` — appelé par `ss-node enroler` sur le nouveau
/// serveur. Authentifié par le seul code à usage unique.
/// Rate-limit par adresse IP : 5 échecs sur une fenêtre glissante de 1 min,
/// au-delà retour `429 Too Many Requests` (protection contre le DoS).
pub async fn api_enrolement(
    State(state): State<Arc<AppState>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    axum::Json(demande): axum::Json<crate::enrolement::Demande>,
) -> Response {
    use axum::http::StatusCode;
    /// Seuil d'échecs par IP sur la fenêtre glissante.
    const ECHECS_MAX_IP: u32 = 5;
    /// Fenêtre glissante du rate-limit (1 minute).
    const FENETRE_IP: Duration = Duration::from_secs(60);

    let ip = ip_pour_limite(addr, &headers);

    // Rate-limit : refuser avant tout traitement si l'IP a dépassé le seuil.
    {
        let maintenant = Instant::now();
        let mut echecs = state.echecs_enrolement_par_ip.lock().unwrap();
        echecs
            .retain(|_, (instant, _)| maintenant.duration_since(*instant) < FENETRE_IP);
        if let Some((_, count)) = echecs.get(&ip) {
            if *count >= ECHECS_MAX_IP {
                return (
                    StatusCode::TOO_MANY_REQUESTS,
                    [("Retry-After", FENETRE_IP.as_secs().to_string())],
                    "Trop de tentatives d'enrôlement depuis cette adresse IP. Réessayez plus tard.",
                )
                    .into_response();
            }
        }
    }

    let Some(dek) = state.dek.as_ref() else {
        return (StatusCode::CONFLICT, "Cette machine ne détient pas la DEK du cluster.").into_response();
    };
    if !state.invitations.consommer(&demande.code) {
        // Échec d'enrôlement : incrémenter le compteur de cette IP.
        {
            let maintenant = Instant::now();
            let mut echecs = state.echecs_enrolement_par_ip.lock().unwrap();
            let entree = echecs.entry(ip).or_insert((maintenant, 0));
            entree.0 = maintenant;
            entree.1 += 1;
        }
        println!("  Enrôlement : code refusé");
        return (StatusCode::FORBIDDEN, "Code d'enrôlement invalide, expiré ou déjà utilisé.").into_response();
    }
    match crate::enrolement::sceller_pour(dek, &demande.cle_publique) {
        Ok(dek_scellee) => {
            println!("  Enrôlement : DEK scellée pour un nouveau serveur");
            axum::Json(crate::enrolement::Reponse { dek_scellee }).into_response()
        }
        Err(e) => (StatusCode::BAD_REQUEST, e.to_string()).into_response(),
    }
}

// ── Accueil — application hébergée ────────────────────────────────────────────

/// Page d'accueil du nœud. L'application métier intégrée (stock) a été retirée
/// en V3 : c'est ici que sera servie l'interface du SaaS externe confié à
/// AMANE (étape 3 de la refonte, reverse proxy).
pub async fn accueil(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<User>,
) -> Html<String> {
    let content = r#"<div class="page-title">Application hébergée</div>
<div class="page-sub">Le SaaS confié à AMANE s'exécute sur ce cluster</div>

<div class="cluster-card">
  <div class="empty">Aucune application n'est encore hébergée sur ce nœud.<br>
  Son interface sera servie ici, telle que son éditeur l'a conçue.</div>
</div>"#;

    let content = if user.role == "admin" {
        format!("{}{}", bandeau_recuperation(&state).await, content)
    } else {
        content.to_string()
    };
    Html(layout("Application hébergée", "accueil", &user, &state.tenant_name, &content))
}

// ── Admin dashboard ───────────────────────────────────────────────────────────

/// Page « Cluster » à partir de l'état Patroni : membres, rôles, époque et
/// état du quorum (garde en lecture, `ss_consensus::evaluer_quorum`).
fn page_cluster_patroni(etat: &crate::patroni::EtatPatroni) -> String {
    use ss_consensus::{evaluer_quorum, EtatQuorum, Observation, RoleMembre};

    let (bandeau, couleur) = match evaluer_quorum(&etat.observation) {
        EtatQuorum::Sain => ("✓ Cluster sain : primaire et copie synchrone".to_string(), "#065F46"),
        EtatQuorum::SousLeSeuil(m) => (format!("⚠ Sous le seuil : {m}"), "#92400E"),
        EtatQuorum::Perdu(m) => (format!("✗ Quorum perdu : {m}"), "#991B1B"),
    };
    let lignes: String = match &etat.observation {
        Observation::Injoignable => String::new(),
        Observation::Membres(membres) => membres
            .iter()
            .map(|m| {
                let role = match m.role {
                    RoleMembre::Leader => "Primaire",
                    RoleMembre::SyncStandby => "Standby synchrone",
                    RoleMembre::Replica => "Réplica",
                    RoleMembre::Autre => "—",
                };
                format!(
                    r#"<tr><td class="mono">{nom}</td><td>{role}</td><td>{etat}</td><td class="mono">{tl}</td></tr>"#,
                    nom = esc(&m.nom),
                    etat = esc(&m.etat),
                    tl = m.timeline.map(|t| t.to_string()).unwrap_or_else(|| "—".into()),
                )
            })
            .collect(),
    };
    let tableau = if lignes.is_empty() {
        String::new()
    } else {
        format!(
            r#"<table style="margin-top:14px">
<thead><tr><th>Machine</th><th>Rôle</th><th>État</th><th>Époque (timeline)</th></tr></thead>
<tbody>{lignes}</tbody></table>"#
        )
    };
    format!(
        r#"<div class="page-title">Cluster</div>
<div class="page-sub">État publié par Patroni — les bascules sont décidées par etcd</div>

<div class="cluster-card">
  <div class="cluster-detail">
    <span style="color:{couleur};font-weight:700">{bandeau}</span>
    {tableau}
  </div>
</div>"#,
        bandeau = esc(&bandeau),
    )
}

pub async fn admin_dashboard(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<User>,
) -> Html<String> {
    // Pile V3 : PostgreSQL est joint par HAProxy (toujours le primaire), le
    // rôle de chaque machine se lit donc dans Patroni.
    if let Ok(base) = std::env::var("PATRONI_URL") {
        if !base.is_empty() {
            let etat = crate::patroni::lire_etat(&base).await;
            let content = format!("{}{}", bandeau_recuperation(&state).await, page_cluster_patroni(&etat));
            return Html(layout("Cluster", "cluster", &user, &state.tenant_name, &content));
        }
    }
    let cluster = super::get_cluster_info(&state.pool).await;

    let (role_label, role_class, replication_info) = if cluster.is_primary {
        let sb_count = cluster.standbys.len();
        let repl = if sb_count == 0 {
            r#"<span style="color:#92400E">⚠ Aucun nœud secondaire connecté</span>"#.to_string()
        } else {
            format!(
                r#"<span style="color:#065F46">✓ {} nœud(s) secondaire(s) connecté(s)</span>"#,
                sb_count
            )
        };
        ("Primaire", "role-primary", repl)
    } else {
        let lag = cluster.replication_lag.as_deref().unwrap_or("inconnue");
        let host = esc_opt(&cluster.primary_host);
        let repl = format!(
            r#"Réplique du nœud <strong>{}</strong> — état : <strong>{}</strong>"#,
            if host.is_empty() { "inconnu".to_string() } else { host },
            lag
        );
        ("Secondaire", "role-standby", repl)
    };

    let standbys_table = if cluster.is_primary && !cluster.standbys.is_empty() {
        let rows: String = cluster.standbys.iter().map(|s| {
            let addr = match &s.client_addr {
                Some(ip) => format!(r#"<span class="mono">{}</span>"#, esc(ip)),
                None => r#"<span style="color:var(--mu)">—</span>"#.to_string(),
            };
            format!(
                r#"<tr>
  <td>{addr}</td>
  <td class="mono" style="color:var(--mu);font-size:.78rem">{name}</td>
  <td><span class="badge ok">{state}</span></td>
</tr>"#,
                name = esc(&s.name),
                state = esc(&s.state),
            )
        }).collect();
        format!(
            r#"<table style="margin-top:14px">
<thead><tr><th>Adresse IP</th><th>Application</th><th>État réplication</th></tr></thead>
<tbody>{rows}</tbody></table>"#
        )
    } else if cluster.is_primary {
        r#"<p style="margin-top:10px;font-size:.83rem;color:#92400E">⚠ Aucun nœud secondaire connecté — bascule manuelle uniquement.</p>"#.to_string()
    } else {
        String::new()
    };

    let content = format!(
        r#"<div class="page-title">Cluster</div>
<div class="page-sub">État du cluster PostgreSQL de ce nœud</div>

<div class="cluster-card">
  <div class="cluster-role">
    <span class="role-badge {role_class}">{role_label}</span>
    <span style="font-weight:700;font-size:.95rem">Ce nœud</span>
  </div>
  <div class="cluster-detail">
    {replication_info}
    {standbys_table}
  </div>
</div>"#,
    );

    let content = format!("{}{}", bandeau_recuperation(&state).await, content);
    Html(layout("Cluster", "cluster", &user, &state.tenant_name, &content))
}

// ── Admin — utilisateurs ──────────────────────────────────────────────────────

pub async fn users_list(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<User>,
) -> Html<String> {
    let users = match super::list_users(&state.pool).await {
        Ok(v) => v,
        Err(e) => {
            return Html(layout(
                "Utilisateurs",
                "utilisateurs",
                &user,
                &state.tenant_name,
                &format!(r#"<div class="err-bar">Erreur : {}</div>"#, esc(&e.to_string())),
            ));

        }
    };

    let rows: String = users
        .iter()
        .map(|u| {
            let role_badge = if u.role == "admin" {
                r#"<span class="badge badge-admin">Admin</span>"#
            } else {
                r#"<span class="badge badge-emp">Employé</span>"#
            };
            let status_badge = if u.is_active {
                r#"<span class="badge ok">Actif</span>"#
            } else {
                r#"<span class="badge badge-off">Inactif</span>"#
            };
            let toggle_btn = if u.role != "admin" {
                let (btn_class, btn_label) = if u.is_active {
                    ("btn-d", "Désactiver")
                } else {
                    ("btn-y", "Activer")
                };
                format!(
                    r#"<form method="post" action="/amane/admin/utilisateurs/{id}/toggle" style="display:inline">
  <button type="submit" class="btn {btn_class} btn-sm">{btn_label}</button>
</form>"#,
                    id = u.id,
                )
            } else {
                String::new()
            };
            let mdp_btn = format!(
                r#"<a href="/amane/admin/utilisateurs/{id}/mdp" class="btn btn-g btn-sm">Mot de passe</a>"#,
                id = u.id,
            );
            format!(
                r#"<tr>
  <td class="mono">{username}</td>
  <td>{full_name}</td>
  <td>{role_badge}</td>
  <td>{status_badge}</td>
  <td style="color:var(--mu);font-size:.78rem">{date}</td>
  <td style="display:flex;gap:6px;flex-wrap:wrap">{mdp_btn}{toggle_btn}</td>
</tr>"#,
                username = esc(&u.username),
                full_name = esc(&u.full_name),
                date = u.created_at.format("%d/%m/%Y").to_string(),
            )
        })
        .collect();

    let active_count = users.iter().filter(|u| u.is_active).count();
    let admin_count  = users.iter().filter(|u| u.role == "admin" && u.is_active).count();
    let emp_count    = users.iter().filter(|u| u.role == "employee" && u.is_active).count();

    let content = format!(
        r#"<div class="row-split">
  <div>
    <div class="page-title">Utilisateurs</div>
    <div class="page-sub">{n} compte(s) enregistré(s)</div>
  </div>
  <a href="/amane/admin/utilisateurs/nouveau" class="btn btn-p">+ Nouvel utilisateur</a>
</div>

<div class="stats" style="margin-bottom:24px">
  <div class="sc">
    <div class="sl">Comptes actifs</div>
    <div class="sv">{active_count}</div>
  </div>
  <div class="sc">
    <div class="sl">Administrateurs</div>
    <div class="sv">{admin_count}</div>
  </div>
  <div class="sc">
    <div class="sl">Employés</div>
    <div class="sv">{emp_count}</div>
  </div>
</div>

<div class="panel">
  <table>
    <thead><tr>
      <th>Identifiant</th><th>Nom complet</th><th>Rôle</th><th>Statut</th><th>Créé le</th><th>Actions</th>
    </tr></thead>
    <tbody>{rows}</tbody>
  </table>
</div>"#,
        n = users.len(),
    );

    Html(layout("Utilisateurs", "utilisateurs", &user, &state.tenant_name, &content))
}

pub async fn user_form(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<User>,
) -> Html<String> {
    let content = r#"<div class="page-title">Nouvel utilisateur</div>
<div class="page-sub">Créez un compte pour un employé ou un administrateur.</div>
<div class="panel">
  <div class="ph"><span class="pt">Informations du compte</span></div>
  <div style="padding:24px">
  <form method="post" action="/amane/admin/utilisateurs/nouveau">
    <div class="form-grid">
      <div class="fg">
        <label for="username">Identifiant *</label>
        <input id="username" name="username" required placeholder="ex : jean.dupont" maxlength="100" autocomplete="off">
      </div>
      <div class="fg">
        <label for="full_name">Nom complet *</label>
        <input id="full_name" name="full_name" required placeholder="ex : Jean Dupont" maxlength="200">
      </div>
      <div class="fg">
        <label for="role">Rôle *</label>
        <select id="role" name="role">
          <option value="employee">Employé — accès à l'application hébergée</option>
          <option value="admin">Administrateur — accès complet</option>
        </select>
      </div>
      <div class="fg">
        <label for="password">Mot de passe *</label>
        <input id="password" name="password" type="password" required minlength="6" autocomplete="new-password" placeholder="Minimum 6 caractères">
      </div>
      <div class="fg">
        <label for="password2">Confirmer le mot de passe *</label>
        <input id="password2" name="password2" type="password" required autocomplete="new-password" placeholder="Répéter le mot de passe">
      </div>
    </div>
    <div class="fa">
      <button type="submit" class="btn btn-p">Créer le compte</button>
      <a href="/amane/admin/utilisateurs" class="btn btn-g">Annuler</a>
    </div>
  </form>
  </div>
</div>"#;

    Html(layout("Nouvel utilisateur", "utilisateurs", &user, &state.tenant_name, content))
}

#[derive(Deserialize)]
pub struct UserForm {
    pub username: String,
    pub full_name: String,
    pub role: String,
    pub password: String,
    pub password2: String,
}

pub async fn user_create(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<User>,
    Form(f): Form<UserForm>,
) -> impl IntoResponse {
    let username = f.username.trim();
    let full_name = f.full_name.trim();

    if username.is_empty() || full_name.is_empty() {
        return error_admin(
            "Identifiant et nom complet sont obligatoires.",
            &user,
            &state.tenant_name,
        )
        .into_response();
    }
    if f.password.len() < 6 {
        return error_admin(
            "Le mot de passe doit contenir au moins 6 caractères.",
            &user,
            &state.tenant_name,
        )
        .into_response();
    }
    if f.password != f.password2 {
        return error_admin(
            "Les mots de passe ne correspondent pas.",
            &user,
            &state.tenant_name,
        )
        .into_response();
    }
    let role = if f.role == "admin" { "admin" } else { "employee" };

    match super::create_user(&state.pool, username, full_name, role, &f.password).await {
        Ok(_) => Redirect::to("/amane/admin/utilisateurs").into_response(),
        Err(e) => {
            let msg = if e.to_string().contains("unique") {
                "Cet identifiant est déjà utilisé.".to_string()
            } else {
                e.to_string()
            };
            error_admin(&msg, &user, &state.tenant_name).into_response()
        }
    }
}

pub async fn user_toggle(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<User>,
    Path(id): Path<Uuid>,
) -> impl IntoResponse {
    match super::toggle_user(&state.pool, id).await {
        Ok(_) => Redirect::to("/amane/admin/utilisateurs").into_response(),
        Err(e) => error_admin(&e.to_string(), &user, &state.tenant_name).into_response(),
    }
}

pub async fn user_mdp_form(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<User>,
    Path(id): Path<Uuid>,
) -> Html<String> {
    let content = format!(
        r#"<div class="page-title">Changer le mot de passe</div>
<div class="page-sub">Définissez un nouveau mot de passe pour ce compte.</div>
<div class="panel">
  <div class="ph"><span class="pt">Nouveau mot de passe</span></div>
  <div style="padding:24px">
  <form method="post" action="/amane/admin/utilisateurs/{id}/mdp">
    <div class="form-grid">
      <div class="fg">
        <label for="password">Nouveau mot de passe *</label>
        <input id="password" name="password" type="password" required minlength="6" autocomplete="new-password" placeholder="Minimum 6 caractères">
      </div>
      <div class="fg">
        <label for="password2">Confirmer *</label>
        <input id="password2" name="password2" type="password" required autocomplete="new-password" placeholder="Répéter le mot de passe">
      </div>
    </div>
    <div class="fa">
      <button type="submit" class="btn btn-p">Enregistrer</button>
      <a href="/amane/admin/utilisateurs" class="btn btn-g">Annuler</a>
    </div>
  </form>
  </div>
</div>"#,
    );
    Html(layout("Changer le mot de passe", "utilisateurs", &user, &state.tenant_name, &content))
}

#[derive(Deserialize)]
pub struct MdpForm {
    pub password: String,
    pub password2: String,
}

pub async fn user_mdp_change(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<User>,
    Path(id): Path<Uuid>,
    Form(f): Form<MdpForm>,
) -> impl IntoResponse {
    if f.password.len() < 6 {
        return error_admin(
            "Le mot de passe doit contenir au moins 6 caractères.",
            &user,
            &state.tenant_name,
        )
        .into_response();
    }
    if f.password != f.password2 {
        return error_admin(
            "Les mots de passe ne correspondent pas.",
            &user,
            &state.tenant_name,
        )
        .into_response();
    }
    match super::update_password(&state.pool, id, &f.password).await {
        Ok(_) => Redirect::to("/amane/admin/utilisateurs").into_response(),
        Err(e) => error_admin(&e.to_string(), &user, &state.tenant_name).into_response(),
    }
}

// ── Helper ────────────────────────────────────────────────────────────────────

fn error_admin(msg: &str, user: &User, tenant: &str) -> Html<String> {
    Html(layout(
        "Erreur",
        "utilisateurs",
        user,
        tenant,
        &format!(r#"<div class="err-bar">⚠️ <strong>Erreur :</strong> {}</div><a href="/amane/admin/utilisateurs" class="btn btn-g">← Retour</a>"#, esc(msg)),
    ))
}


// ── Récupération de la DEK après perte totale (étape 8, ADR-010) ─────────────

/// Bandeau des pages d'administration tant que la récupération n'est pas
/// configurée (garde-fou d'ADR-010 : alerter, jamais bloquer).
async fn bandeau_recuperation(state: &AppState) -> String {
    use crate::recuperation::Etat;
    match crate::recuperation::etat(&state.pool).await {
        Ok(Etat::Configuree { .. }) | Err(_) => String::new(),
        Ok(_) => r#"<div class="alert-bar" style="background:#FEE2E2;border-color:#FCA5A5;color:#991B1B">
  ⚠ Installation incomplète : la récupération des données n'est pas configurée. Si tous les serveurs
  étaient perdus, les sauvegardes seraient illisibles. <a href="/amane/admin/recuperation" style="color:inherit;font-weight:700">Configurer</a></div>"#
            .to_string(),
    }
}

fn page_recuperation(state: &AppState, etat: &crate::recuperation::Etat, erreur: Option<&str>) -> String {
    use crate::recuperation::{Etat, PASSPHRASE_MIN};
    let statut = match etat {
        Etat::Configuree { par, le, jeu, .. } => format!(
            r#"<p style="color:#065F46;font-weight:700">✓ Configurée le {} par {} — jeu de parts {}</p>
<p style="margin-top:8px">Reconfigurer crée une nouvelle passphrase et trois nouvelles feuilles. <strong>Les anciennes
  feuilles restent capables de reconstituer la DEK</strong> avec l'ancienne passphrase : leur bloc la contient, et la DEK
  ne change pas. Détruisez-les une fois les nouvelles rangées.</p>"#,
            le.format("%d/%m/%Y"),
            esc(par),
            esc(jeu)
        ),
        Etat::Reportee { par, le } => format!(
            r#"<p style="color:#991B1B;font-weight:700">⚠ Reportée le {} par {}. Tant qu'elle n'est pas configurée,
  la perte de tous les serveurs rendrait les sauvegardes illisibles.</p>"#,
            le.format("%d/%m/%Y"),
            esc(par)
        ),
        Etat::NonConfiguree => r#"<p style="color:#991B1B;font-weight:700">⚠ Pas encore configurée. Si tous les serveurs étaient
  perdus, les sauvegardes du relais seraient illisibles.</p>"#
            .to_string(),
    };
    let formulaire = if state.dek.is_none() {
        r#"<div class="empty">Cette machine ne détient pas la DEK du cluster. Ouvrez cette page sur le premier
  serveur, ou sur un serveur déjà enrôlé.</div>"#
            .to_string()
    } else {
        let erreur = erreur
            .map(|e| format!(r#"<div class="alert-bar" style="background:#FEE2E2;border-color:#FCA5A5;color:#991B1B">{}</div>"#, esc(e)))
            .unwrap_or_default();
        let reporter = if matches!(etat, Etat::NonConfiguree) {
            r#"<form method="post" action="/amane/admin/recuperation/reporter" style="margin-top:10px">
  <button type="submit" class="btn" style="background:#F3F4F6">Plus tard (consigné)</button>
</form>"#
        } else {
            ""
        };
        format!(
            r#"{erreur}
<form method="post" action="/amane/admin/recuperation" style="margin-top:14px">
  <label style="display:block;font-weight:600;margin-bottom:4px">Passphrase du gérant (au moins {PASSPHRASE_MIN} caractères)</label>
  <input type="password" name="passphrase" minlength="{PASSPHRASE_MIN}" required autocomplete="new-password"
    style="width:100%;max-width:420px;padding:9px;border:1px solid #D1D5DB;border-radius:8px">
  <label style="display:block;font-weight:600;margin:10px 0 4px">Confirmation</label>
  <input type="password" name="confirmation" minlength="{PASSPHRASE_MIN}" required autocomplete="new-password"
    style="width:100%;max-width:420px;padding:9px;border:1px solid #D1D5DB;border-radius:8px">
  <p style="margin:10px 0;color:var(--mu);font-size:.83rem">Seul le gérant doit la connaître. Elle n'est ni conservée
    ni transmise : perdue, elle ne peut pas être retrouvée. Préférez une phrase de plusieurs mots.</p>
  <button type="submit" class="btn btn-p">Configurer et imprimer les trois feuilles</button>
</form>{reporter}"#
        )
    };
    format!(
        r#"<div class="page-title">Récupération des données</div>
<div class="page-sub">Retrouver la DEK si tous les serveurs étaient perdus — passphrase du gérant et deux feuilles sur trois</div>
<div class="cluster-card">{statut}
<p style="margin-top:12px">La configuration produit <strong>trois feuilles</strong> à ranger dans trois lieux différents
  (coffre, notaire, domicile du gérant). Deux feuilles et la passphrase suffisent à reconstituer la clé ;
  une feuille seule, ou la passphrase seule, ne révèle rien.</p>
{formulaire}</div>"#
    )
}

pub async fn recuperation_page(State(state): State<Arc<AppState>>, Extension(user): Extension<User>) -> Html<String> {
    let etat = crate::recuperation::etat(&state.pool).await.unwrap_or(crate::recuperation::Etat::NonConfiguree);
    Html(layout("Récupération", "recuperation", &user, &state.tenant_name, &page_recuperation(&state, &etat, None)))
}

#[derive(Deserialize)]
pub struct RecuperationForm {
    pub passphrase: String,
    pub confirmation: String,
}

async fn recuperation_erreur(state: &AppState, user: &User, message: &str) -> Response {
    let etat = crate::recuperation::etat(&state.pool).await.unwrap_or(crate::recuperation::Etat::NonConfiguree);
    Html(layout("Récupération", "recuperation", user, &state.tenant_name, &page_recuperation(state, &etat, Some(message))))
        .into_response()
}

pub async fn recuperation_configurer(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<User>,
    Form(f): Form<RecuperationForm>,
) -> Response {
    let Some(dek) = state.dek.clone() else {
        return recuperation_erreur(&state, &user, "Cette machine ne détient pas la DEK du cluster.").await;
    };
    let passphrase = zeroize::Zeroizing::new(f.passphrase);
    let confirmation = zeroize::Zeroizing::new(f.confirmation);
    if *passphrase != *confirmation {
        return recuperation_erreur(&state, &user, "Les deux saisies de la passphrase diffèrent.").await;
    }
    // Argon2id (64 Mio) hors de la boucle asynchrone.
    let calcul = tokio::task::spawn_blocking(move || {
        crate::recuperation::configurer(&dek, &passphrase, ss_crypto::ParametresArgon2::RFC9106)
    })
    .await;
    let feuille = match calcul {
        Ok(Ok(f)) => f,
        Ok(Err(e)) => return recuperation_erreur(&state, &user, &e.to_string()).await,
        Err(_) => return recuperation_erreur(&state, &user, "Calcul interrompu — réessayez.").await,
    };
    if let Err(e) = crate::recuperation::enregistrer_configuration(&state.pool, &feuille, &user.username).await {
        return recuperation_erreur(&state, &user, &format!("Enregistrement impossible : {e}")).await;
    }
    let depot = match &state.relais {
        Some(relais) => relais.deposer(&feuille.blob).await.map_err(|e| e.to_string()),
        None => Err("relais inconnu (TENANT_ID absent)".to_string()),
    };
    match &depot {
        Ok(()) => println!("  Récupération : configurée par {}, blob déposé sur le relais (jeu {})", user.username, feuille.jeu),
        Err(e) => println!("  Récupération : configurée par {}, dépôt sur le relais impossible — {e}", user.username),
    }
    Html(page_feuilles(&state.tenant_name, &feuille, depot.err().as_deref())).into_response()
}

pub async fn recuperation_reporter(State(state): State<Arc<AppState>>, Extension(user): Extension<User>) -> Response {
    match crate::recuperation::reporter(&state.pool, &user.username).await {
        Ok(()) => {
            println!("  Récupération : reportée par {}", user.username);
            Redirect::to("/amane/admin").into_response()
        }
        Err(e) => Html(format!("Report impossible : {}", esc(&e.to_string()))).into_response(),
    }
}

/// Les trois feuilles, affichées une seule fois : les parts ne sont conservées
/// nulle part. Une feuille par page à l'impression.
pub(crate) fn page_feuilles(tenant: &str, feuille: &crate::recuperation::Feuille, erreur_relais: Option<&str>) -> String {
    let date = chrono::Utc::now().format("%d/%m/%Y");
    let avertissement_relais = match erreur_relais {
        Some(e) => format!(
            r#"<p class="ecran alerte">Le blob n'a pas pu être déposé sur le relais ({}). Il sera redéposé à la prochaine
  sauvegarde ; en attendant, le bloc imprimé sur chaque feuille suffit.</p>"#,
            esc(e)
        ),
        None => String::new(),
    };
    let feuilles: String = feuille
        .parts
        .iter()
        .enumerate()
        .map(|(i, part)| {
            format!(
                r#"<section class="feuille">
  <h1>AMANE — Récupération des données</h1>
  <p class="meta">{tenant} · jeu de parts <strong>{jeu}</strong> · établie le {date}</p>
  <h2>Part {n} sur 3</h2>
  <p class="code">{part}</p>
  <p>Conservez cette feuille <strong>seule</strong>, dans un lieu différent des deux autres. Deux feuilles et la
    passphrase du gérant reconstituent la clé de chiffrement du cluster ; une feuille seule ne révèle rien.</p>
  <h3>Bloc de récupération</h3>
  <p class="bloc">{bloc}</p>
  <p class="petit">Le bloc est aussi conservé, chiffré, sur le relais. Il ne sert qu'avec la passphrase et deux parts.</p>
  <h3>Après la perte de tous les serveurs</h3>
  <ol>
    <li>Réinstaller un serveur avec l'installeur de l'espace PME.</li>
    <li><code>docker exec -it ss-node ss-node recuperer</code> (ajouter <code>--bloc</code> si le relais est indisponible),
      puis saisir la passphrase et deux parts.</li>
    <li><code>docker restart ss-node</code>, puis <code>ss-node restaurer --base amane</code> et
      <code>--base application</code>.</li>
  </ol>
</section>"#,
                tenant = esc(tenant),
                jeu = esc(&feuille.jeu),
                n = i + 1,
                part = esc(part),
                bloc = esc(&feuille.bloc),
            )
        })
        .collect();
    format!(
        r#"<!DOCTYPE html>
<html lang="fr"><head><meta charset="UTF-8"><title>Récupération — trois feuilles</title>
<style>
body{{font-family:system-ui,sans-serif;color:#111;margin:0;padding:24px;background:#F3F4F6}}
.ecran{{max-width:760px;margin:0 auto 16px;padding:12px 16px;border-radius:10px;background:#FEF3C7;color:#92400E}}
.ecran.alerte{{background:#FEE2E2;color:#991B1B}}
.feuille{{background:#fff;max-width:760px;margin:0 auto 24px;padding:32px;border-radius:10px}}
h1{{font-size:1.2rem}} h2{{font-size:1.6rem;margin:18px 0 8px}} h3{{font-size:1rem;margin:16px 0 6px}}
.meta{{color:#4B5563}} .petit{{font-size:.8rem;color:#4B5563}}
.code{{font-family:ui-monospace,monospace;font-size:1.25rem;font-weight:700;letter-spacing:.06em;word-break:break-all;
  border:2px solid #111;border-radius:8px;padding:14px}}
.bloc{{font-family:ui-monospace,monospace;font-size:.85rem;word-break:break-all;border:1px dashed #6B7280;padding:10px}}
ol{{margin-left:20px}} li{{margin:4px 0}}
@media print{{body{{background:#fff;padding:0}} .ecran{{display:none}}
  .feuille{{page-break-after:always;border-radius:0;margin:0;max-width:none}}}}
</style></head><body>
<div class="ecran"><strong>Imprimez maintenant ces trois feuilles</strong> (une par page). Cette page ne sera plus jamais
  affichée : les parts ne sont conservées nulle part. <button onclick="window.print()">Imprimer</button>
  · <a href="/amane/admin/recuperation">Terminé</a></div>
{avertissement_relais}
{feuilles}
</body></html>"#
    )
}
