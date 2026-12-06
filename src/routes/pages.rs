use super::{current_user, render, Ctx};
use crate::{AppState, models::skills_to_string};
use axum::{
    extract::{Query, State},
    http::HeaderMap,
    response::{Html, Redirect},
    Form,
};
use serde::Deserialize;

// homepage
pub async fn home_handler(State(state): State<AppState>, headers: HeaderMap) -> Html<String> {
    let ctx = Ctx {
        user: current_user(&state, &headers),
        ..Default::default()
    };
    Html(render(&state, "index.html", ctx))
}

// signup page
pub async fn signup_page(State(state): State<AppState>, headers: HeaderMap) -> Html<String> {
    let ctx = Ctx {
        user: current_user(&state, &headers),
        ..Default::default()
    };
    Html(render(&state, "signup.html", ctx))
}

// login page
pub async fn login_page(State(state): State<AppState>, headers: HeaderMap) -> Html<String> {
    let ctx = Ctx {
        user: current_user(&state, &headers),
        ..Default::default()
    };
    Html(render(&state, "login.html", ctx))
}

// show the profile page
pub async fn profile_page(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Html<String>, Redirect> {
    let Some(user) = current_user(&state, &headers) else {
        return Err(Redirect::to("/login"));
    };
    let ctx = Ctx {
        user: Some(user.clone()),
        teach: skills_to_string(&user.teach),
        want: skills_to_string(&user.want),
        ..Default::default()
    };
    Ok(Html(render(&state, "profile.html", ctx)))
}

#[derive(Deserialize)]
// the form data
pub struct ProfileForm {
    teach: String,
    want: String,
}

// save the profile
pub async fn profile_post(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<ProfileForm>,
) -> Result<Redirect, Html<String>> {
    let Some(user) = current_user(&state, &headers) else {
        return Err(Html("<p>You need to log in first. <a href='/login'>Log in</a></p>".to_string()));
    };
    let teach = form.teach.trim().to_string();
    let want = form.want.trim().to_string();
    if let Err(e) = state.db.update_profile(user.id, &teach, &want) {
        let ctx = Ctx {
            user: Some(user),
            error: Some(format!("could not save profile: {}", e)),
            teach: teach.clone(),
            want: want.clone(),
            ..Default::default()
        };
        return Err(Html(render(&state, "profile.html", ctx)));
    }
    Ok(Redirect::to("/profile"))
}

#[derive(Deserialize, Default)]
// the search query
pub struct SearchParams {
    q: Option<String>,
}

// show members, with search
pub async fn members_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<SearchParams>,
) -> Html<String> {
    let q = params.q.unwrap_or_default();
    let user = current_user(&state, &headers);
    let mut members = state.db.list_members(&q).unwrap_or_default();
    members.retain(|m| Some(m.id) != user.as_ref().map(|u| u.id));
    let ctx = Ctx {
        user,
        members,
        q: q.clone(),
        ..Default::default()
    };
    Html(render(&state, "members.html", ctx))
}

// show your matches
pub async fn matches_page(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Html<String>, Redirect> {
    let Some(user) = current_user(&state, &headers) else {
        return Err(Redirect::to("/login"));
    };
    let mut ctx = Ctx::default();
    for trade in state.db.find_trades(&user).unwrap_or_default() {
        match (trade.they_teach.is_empty(), trade.you_teach.is_empty()) {
            (false, false) => ctx.two_way.push(trade),
            (false, true) => ctx.they_teach_you.push(trade),
            _ => ctx.you_teach_them.push(trade),
        }
    }
    ctx.user = Some(user);
    Ok(Html(render(&state, "matches.html", ctx)))
}

// helper used by auth handlers to render an error page
// render page with error
pub fn render_error_page(state: &AppState, template: &str, user: Option<crate::models::User>, error: &str, teach: &str, want: &str) -> Html<String> {
    let ctx = Ctx {
        user,
        error: Some(error.to_string()),
        teach: teach.to_string(),
        want: want.to_string(),
        ..Default::default()
    };
    Html(render(state, template, ctx))
}

// someone's public page: what they teach and want, their flyers, and their reviews
pub async fn user_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    axum::extract::Path(username): axum::extract::Path<String>,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    let user = current_user(&state, &headers);
    let Some(profile) = state.db.find_user_by_username(&username).unwrap_or(None) else {
        let ctx = Ctx { user, ..Default::default() };
        return (axum::http::StatusCode::NOT_FOUND, Html(render(&state, "user.html", ctx))).into_response();
    };
    let flyers = state
        .db
        .flyers_by_user(profile.id)
        .unwrap_or_default()
        .into_iter()
        .filter(|f| f.published)
        .collect();
    let reviews = state.db.reviews_for(profile.id).unwrap_or_default();
    let rating = if reviews.is_empty() {
        0.0
    } else {
        reviews.iter().map(|r| r.stars as f64).sum::<f64>() / reviews.len() as f64
    };
    let swaps_done = state.db.completed_count(profile.id).unwrap_or(0);
    let is_owner = user.as_ref().is_some_and(|u| u.id == profile.id);
    let ctx = Ctx { user, profile: Some(profile), flyers, reviews, rating, swaps_done, is_owner, ..Default::default() };
    Html(render(&state, "user.html", ctx)).into_response()
}
