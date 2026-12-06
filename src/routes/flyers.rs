use super::{current_user, render, Ctx};
use crate::{
    AppState,
    models::{skills_match, Flyer, User, FLYER_COLORS, FLYER_KINDS},
};
use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{Html, IntoResponse, Redirect, Response},
    Form,
};
use serde::Deserialize;

// longest title and details a flyer can have
const MAX_TITLE: usize = 60;
const MAX_DETAILS: usize = 300;

#[derive(Deserialize, Default)]
// board filters from the url
pub struct BoardParams {
    q: Option<String>,
    kind: Option<String>,
    sort: Option<String>,
}

// label a flyer with how it lines up with the viewer
fn note_matches(flyers: &mut [Flyer], viewer: &User, teach: &[String], want: &[String]) {
    for flyer in flyers.iter_mut() {
        flyer.match_note = if flyer.user_id == viewer.id {
            "Your flyer".to_string()
        } else if flyer.kind == "offer" && want.iter().any(|w| skills_match(&flyer.title, w)) {
            "Teaches something you want".to_string()
        } else if flyer.kind == "request" && teach.iter().any(|t| skills_match(&flyer.title, t)) {
            "Wants something you teach".to_string()
        } else {
            String::new()
        };
    }
}

// the board: every published flyer, with search, filter and sort
pub async fn board_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<BoardParams>,
) -> Html<String> {
    let user = current_user(&state, &headers);
    let q = params.q.unwrap_or_default().trim().to_string();
    let kind = params.kind.filter(|k| FLYER_KINDS.contains(&k.as_str())).unwrap_or_default();
    let sort = params.sort.unwrap_or_default();

    let mut flyers = state.db.published_flyers().unwrap_or_default();
    if !kind.is_empty() {
        flyers.retain(|f| f.kind == kind);
    }
    if !q.is_empty() {
        let lower = q.to_lowercase();
        flyers.retain(|f| {
            f.title.to_lowercase().contains(&lower)
                || f.details.to_lowercase().contains(&lower)
                || f.username.to_lowercase().contains(&lower)
                || skills_match(&f.title, &q)
        });
    }
    if let Some(u) = &user {
        let sets = state.db.skill_sets().unwrap_or_default();
        let (teach, want) = sets.get(&u.id).cloned().unwrap_or_default();
        note_matches(&mut flyers, u, &teach, &want);
    }
    // already newest first from the db
    match sort.as_str() {
        "oldest" => flyers.reverse(),
        "popular" => flyers.sort_by(|a, b| b.views.cmp(&a.views)),
        "for-you" => flyers.sort_by_key(|f| f.match_note.is_empty() || f.match_note == "Your flyer"),
        _ => {}
    }

    let ctx = Ctx { user, flyers, q, kind, sort, ..Default::default() };
    Html(render(&state, "board.html", ctx))
}

// one flyer on its own page
pub async fn flyer_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    let user = current_user(&state, &headers);
    show_flyer(&state, user, id, StatusCode::OK, Ctx::default())
}

// build the flyer page. `form` carries a swap form error and what was typed, if any
pub fn show_flyer(state: &AppState, user: Option<User>, id: i64, status: StatusCode, form: Ctx) -> Response {
    let flyer = state.db.flyer_by_id(id).unwrap_or(None);
    let is_owner = matches!((&flyer, &user), (Some(f), Some(u)) if f.user_id == u.id);

    // drafts are only visible to the person who made them
    let Some(mut flyer) = flyer.filter(|f| f.published || is_owner) else {
        let ctx = Ctx { user, ..Default::default() };
        return (StatusCode::NOT_FOUND, Html(render(state, "flyer.html", ctx))).into_response();
    };

    // count the view, and tell the owner the first time someone finds it
    if let Some(u) = user.as_ref().filter(|_| !is_owner) {
        if state.db.record_view(flyer.id, u.id).unwrap_or(false) {
            flyer.views += 1;
            let message = format!("{} looked at your flyer “{}”.", u.username, flyer.title);
            let _ = state.db.add_notification(flyer.user_id, &message, &format!("/flyers/{}", flyer.id));
        }
    }

    // their other flyers on the board
    let mut more: Vec<Flyer> = state
        .db
        .published_flyers()
        .unwrap_or_default()
        .into_iter()
        .filter(|f| f.user_id == flyer.user_id && f.id != flyer.id)
        .collect();

    let mut ctx = Ctx { is_owner, ..form };
    if let Some(u) = &user {
        let sets = state.db.skill_sets().unwrap_or_default();
        let (teach, want) = sets.get(&u.id).cloned().unwrap_or_default();
        note_matches(std::slice::from_mut(&mut flyer), u, &teach, &want);
        note_matches(&mut more, u, &teach, &want);

        if is_owner {
            ctx.pending = state.db.pending_count_for_flyer(flyer.id).unwrap_or(0);
        } else {
            ctx.swap = state.db.open_swap_for(flyer.id, u.id).unwrap_or(None);
            // the side of the swap the flyer doesn't fix: what you'd teach for an offer,
            // what you'd learn from them for a request
            let (theirs_teach, theirs_want) = sets.get(&flyer.user_id).cloned().unwrap_or_default();
            ctx.options = if flyer.kind == "offer" {
                swap_options(&teach, &theirs_want)
            } else {
                swap_options(&theirs_teach, &want)
            };
        }
    }

    ctx.user = user;
    ctx.flyer = Some(flyer);
    ctx.flyers = more;
    (status, Html(render(state, "flyer.html", ctx))).into_response()
}

// skills for the "in return" dropdown, with ones the other side is looking for first, no repeats
fn swap_options(skills: &[String], wanted: &[String]) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut options: Vec<String> = skills
        .iter()
        .filter(|s| seen.insert(s.to_lowercase()))
        .cloned()
        .collect();
    options.sort_by_key(|s| !wanted.iter().any(|w| skills_match(s, w)));
    options
}

// the make-a-flyer form
pub async fn new_flyer_page(State(state): State<AppState>, headers: HeaderMap) -> Result<Html<String>, Redirect> {
    let Some(user) = current_user(&state, &headers) else {
        return Err(Redirect::to("/login"));
    };
    let flyer = Flyer {
        kind: "offer".to_string(),
        color: "mint".to_string(),
        username: user.username.clone(),
        ..Default::default()
    };
    let ctx = Ctx { user: Some(user), flyer: Some(flyer), ..Default::default() };
    Ok(Html(render(&state, "flyer_new.html", ctx)))
}

#[derive(Deserialize)]
// the form data
pub struct FlyerForm {
    kind: String,
    title: String,
    #[serde(default)]
    details: String,
    #[serde(default)]
    color: String,
    // "publish" or "draft", from the button they pressed
    #[serde(default)]
    action: String,
}

// save a new flyer
pub async fn create_flyer(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<FlyerForm>,
) -> Response {
    let Some(user) = current_user(&state, &headers) else {
        return Redirect::to("/login").into_response();
    };
    let base = Flyer { username: user.username.clone(), ..Default::default() };
    let Flyer { kind, title, details, color, .. } = match check_flyer(&form, base) {
        Ok(flyer) => flyer,
        Err((flyer, error)) => {
            let ctx = Ctx { user: Some(user), flyer: Some(flyer), error: Some(error), ..Default::default() };
            return (StatusCode::BAD_REQUEST, Html(render(&state, "flyer_new.html", ctx))).into_response();
        }
    };

    let id = match state.db.create_flyer(user.id, &kind, &title, &details, &color) {
        Ok(id) => id,
        Err(_) => return (StatusCode::INTERNAL_SERVER_ERROR, "could not save the flyer, try again").into_response(),
    };
    if form.action == "publish" {
        publish_and_notify(&state, id, &user);
    }
    Redirect::to(&format!("/flyers/{id}")).into_response()
}

// clean up and check what was typed into the flyer form. `base` keeps the id and owner.
// Err gives the flyer back as typed, with what's wrong
fn check_flyer(form: &FlyerForm, base: Flyer) -> Result<Flyer, (Flyer, String)> {
    let flyer = Flyer {
        title: form.title.trim().to_string(),
        details: form.details.trim().to_string(),
        kind: if FLYER_KINDS.contains(&form.kind.as_str()) { form.kind.clone() } else { "offer".to_string() },
        color: if FLYER_COLORS.contains(&form.color.as_str()) { form.color.clone() } else { "mint".to_string() },
        ..base
    };
    let error = if flyer.title.chars().count() < 2 {
        Some(format!("Give your flyer a title (2 to {MAX_TITLE} characters)."))
    } else if flyer.title.chars().count() > MAX_TITLE {
        Some(format!("Keep the title under {MAX_TITLE} characters."))
    } else if flyer.details.chars().count() > MAX_DETAILS {
        Some(format!("Keep the details under {MAX_DETAILS} characters."))
    } else {
        None
    };
    match error {
        Some(error) => Err((flyer, error)),
        None => Ok(flyer),
    }
}

// the edit form, filled in with the flyer as it is now. only the owner gets it
pub async fn edit_flyer_page(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<i64>) -> Response {
    let Some(user) = current_user(&state, &headers) else {
        return Redirect::to("/login").into_response();
    };
    let Some(flyer) = state.db.flyer_by_id(id).unwrap_or(None).filter(|f| f.user_id == user.id) else {
        return (StatusCode::NOT_FOUND, "flyer not found").into_response();
    };
    let ctx = Ctx { user: Some(user), flyer: Some(flyer), ..Default::default() };
    Html(render(&state, "flyer_new.html", ctx)).into_response()
}

// save changes to a flyer. it stays on the board (or stays a draft), and nobody gets re-alerted
pub async fn edit_flyer(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<FlyerForm>,
) -> Response {
    let Some(user) = current_user(&state, &headers) else {
        return Redirect::to("/login").into_response();
    };
    let Some(current) = state.db.flyer_by_id(id).unwrap_or(None).filter(|f| f.user_id == user.id) else {
        return (StatusCode::NOT_FOUND, "flyer not found").into_response();
    };
    let flyer = match check_flyer(&form, current) {
        Ok(flyer) => flyer,
        Err((flyer, error)) => {
            let ctx = Ctx { user: Some(user), flyer: Some(flyer), error: Some(error), ..Default::default() };
            return (StatusCode::BAD_REQUEST, Html(render(&state, "flyer_new.html", ctx))).into_response();
        }
    };
    match state.db.update_flyer(id, user.id, &flyer.kind, &flyer.title, &flyer.details, &flyer.color) {
        Ok(true) => Redirect::to(&format!("/flyers/{id}")).into_response(),
        _ => (StatusCode::INTERNAL_SERVER_ERROR, "could not save the flyer, try again").into_response(),
    }
}

// put a flyer up, and the first time it goes up tell everyone it matches
fn publish_and_notify(state: &AppState, id: i64, owner: &User) -> bool {
    let Ok(Some(first_time)) = state.db.publish_flyer(id, owner.id) else {
        return false;
    };
    if first_time {
        if let Ok(Some(flyer)) = state.db.flyer_by_id(id) {
            notify_matches(state, &flyer);
        }
    }
    true
}

// alert people whose skills line up with a new flyer
fn notify_matches(state: &AppState, flyer: &Flyer) {
    let link = format!("/flyers/{}", flyer.id);
    let Ok(sets) = state.db.skill_sets() else { return };
    for (user_id, (teach, want)) in sets {
        if user_id == flyer.user_id {
            continue;
        }
        let message = if flyer.kind == "offer" && want.iter().any(|w| skills_match(&flyer.title, w)) {
            format!("{} can teach something you want: “{}”.", flyer.username, flyer.title)
        } else if flyer.kind == "request" && teach.iter().any(|t| skills_match(&flyer.title, t)) {
            format!("{} wants to learn something you teach: “{}”.", flyer.username, flyer.title)
        } else {
            continue;
        };
        let _ = state.db.add_notification(user_id, &message, &link);
    }
}

#[derive(Deserialize, Default)]
// where to go after a flyer button
pub struct BackForm {
    #[serde(default)]
    back: String,
}

// after a flyer button, go back to my flyers or the flyer itself
fn back_to(back: &str, id: i64) -> Redirect {
    if back == "mine" {
        Redirect::to("/my-flyers")
    } else {
        Redirect::to(&format!("/flyers/{id}"))
    }
}

// put a draft or taken-down flyer on the board
pub async fn publish_flyer(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<BackForm>,
) -> Response {
    let Some(user) = current_user(&state, &headers) else {
        return Redirect::to("/login").into_response();
    };
    if !publish_and_notify(&state, id, &user) {
        return (StatusCode::NOT_FOUND, "flyer not found").into_response();
    }
    back_to(&form.back, id).into_response()
}

// take a flyer off the board without deleting it
pub async fn unpublish_flyer(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<BackForm>,
) -> Response {
    let Some(user) = current_user(&state, &headers) else {
        return Redirect::to("/login").into_response();
    };
    if !state.db.unpublish_flyer(id, user.id).unwrap_or(false) {
        return (StatusCode::NOT_FOUND, "flyer not found").into_response();
    }
    back_to(&form.back, id).into_response()
}

// delete a flyer for good
pub async fn delete_flyer(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    let Some(user) = current_user(&state, &headers) else {
        return Redirect::to("/login").into_response();
    };
    if !state.db.delete_flyer(id, user.id).unwrap_or(false) {
        return (StatusCode::NOT_FOUND, "flyer not found").into_response();
    }
    Redirect::to("/my-flyers").into_response()
}

// your flyers, drafts included
pub async fn my_flyers_page(State(state): State<AppState>, headers: HeaderMap) -> Result<Html<String>, Redirect> {
    let Some(user) = current_user(&state, &headers) else {
        return Err(Redirect::to("/login"));
    };
    let flyers = state.db.flyers_by_user(user.id).unwrap_or_default();
    let ctx = Ctx { user: Some(user), flyers, ..Default::default() };
    Ok(Html(render(&state, "my_flyers.html", ctx)))
}

// your alerts. opening the page marks them as read
pub async fn notifications_page(State(state): State<AppState>, headers: HeaderMap) -> Result<Html<String>, Redirect> {
    let Some(user) = current_user(&state, &headers) else {
        return Err(Redirect::to("/login"));
    };
    let notifications = state.db.notifications_for(user.id).unwrap_or_default();
    let _ = state.db.mark_all_read(user.id);
    let ctx = Ctx { user: Some(user), notifications, ..Default::default() };
    Ok(Html(render(&state, "notifications.html", ctx)))
}
