use super::{current_user, flyers::show_flyer, render, Ctx};
use crate::{
    AppState,
    models::{Swap, User},
};
use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{Html, IntoResponse, Redirect, Response},
    Form,
};
use serde::Deserialize;

// longest skill name, note and decline reason
const MAX_SKILL: usize = 60;
const MAX_NOTE: usize = 300;
const MAX_REPLY: usize = 200;
// longest place or meeting link, and review comment
const MAX_PLACE: usize = 200;
const MAX_COMMENT: usize = 500;

// the dropdown value for "Something else…"
const OTHER: &str = "__other__";

#[derive(Deserialize)]
// the "Ask to swap" form on a flyer
pub struct SwapForm {
    // a skill from the dropdown, or OTHER
    #[serde(default)]
    pick: String,
    // typed in when they choose "Something else…" (or there's no dropdown)
    #[serde(default)]
    other: String,
    #[serde(default)]
    note: String,
}

// send a swap request from someone else's flyer
pub async fn create_swap(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<SwapForm>,
) -> Response {
    let Some(user) = current_user(&state, &headers) else {
        return Redirect::to("/login").into_response();
    };
    // only flyers on the board can be asked about
    let Some(flyer) = state.db.flyer_by_id(id).unwrap_or(None).filter(|f| f.published) else {
        return (StatusCode::NOT_FOUND, "flyer not found").into_response();
    };

    // the skill picked from the dropdown, or the one typed in
    let pick = form.pick.trim().to_string();
    let chosen = if pick.is_empty() || pick == OTHER { form.other.trim().to_string() } else { pick.clone() };
    let note = form.note.trim().to_string();

    let side = if flyer.kind == "offer" { "teach them" } else { "learn from them" };
    let error = if flyer.user_id == user.id {
        Some("That's your own flyer.".to_string())
    } else if chosen.chars().count() < 2 || chosen.chars().count() > MAX_SKILL {
        Some(format!("Say what you'd {side} in return (2 to {MAX_SKILL} characters)."))
    } else if note.chars().count() > MAX_NOTE {
        Some(format!("Keep the note under {MAX_NOTE} characters."))
    } else {
        None
    };
    // what the person asking learns and teaches
    let (learn, teach) = if flyer.kind == "offer" {
        (flyer.title.clone(), chosen.clone())
    } else {
        (chosen.clone(), flyer.title.clone())
    };

    let result = match error {
        Some(e) => Err((StatusCode::BAD_REQUEST, e)),
        None => match state.db.create_swap(&flyer, user.id, &learn, &teach, &note) {
            Ok(Some(swap_id)) => Ok(swap_id),
            Ok(None) => Err((StatusCode::CONFLICT, format!("You already have a request open with {}.", flyer.username))),
            Err(_) => Err((StatusCode::INTERNAL_SERVER_ERROR, "Couldn't send the request. Try again.".to_string())),
        },
    };
    match result {
        Ok(_) => {
            let message = format!(
                "{} asked to swap on “{}”: they'd teach you “{}” and learn “{}”.",
                user.username, flyer.title, teach, learn
            );
            let _ = state.db.add_notification(flyer.user_id, &message, "/swaps");
            Redirect::to(&format!("/flyers/{id}")).into_response()
        }
        Err((status, error)) => {
            // show the flyer again with the error and what they typed
            let form = Ctx { error: Some(error), pick, other: form.other, note: form.note, ..Default::default() };
            show_flyer(&state, Some(user), id, status, form)
        }
    }
}

// a reason to show on the Swaps page next to the swap it's about
struct FormError {
    status: StatusCode,
    swap_id: i64,
    message: String,
    // what was typed, so they don't lose it
    form: Vec<(&'static str, String)>,
}

// load a swap for someone who's part of it. people outside the swap don't get to know it exists
fn load(state: &AppState, headers: &HeaderMap, id: i64) -> Result<(User, Swap), Response> {
    let Some(user) = current_user(state, headers) else {
        return Err(Redirect::to("/login").into_response());
    };
    match state.db.swap_by_id(id).unwrap_or(None) {
        Some(swap) if is_part_of(&swap, &user) => Ok((user, swap)),
        _ => Err((StatusCode::NOT_FOUND, "swap not found").into_response()),
    }
}

// is this user one of the two people in the swap
fn is_part_of(swap: &Swap, user: &User) -> bool {
    swap.requester_id == user.id || swap.owner_id == user.id
}

// the other person in the swap: (their id, their name)
fn other_person(swap: &Swap, user: &User) -> (i64, String) {
    if swap.requester_id == user.id {
        (swap.owner_id, swap.owner.clone())
    } else {
        (swap.requester_id, swap.requester.clone())
    }
}

#[derive(Deserialize, Default)]
// accept, decline or cancel. `back` is "flyer" when the button was on the flyer page
pub struct AnswerForm {
    #[serde(default)]
    reply: String,
    #[serde(default)]
    back: String,
}

// the flyer owner says yes
pub async fn accept_swap(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<i64>) -> Response {
    let (user, swap) = match load(&state, &headers, id) {
        Ok(found) => found,
        Err(response) => return response,
    };
    if swap.owner_id != user.id {
        return (StatusCode::FORBIDDEN, format!("Only {} can answer this request.", swap.owner)).into_response();
    }
    // false when it was already answered, e.g. a double click. nothing changes then
    if state.db.answer_swap(id, user.id, true, "").unwrap_or(false) {
        let message = format!(
            "{} accepted your swap: you'll learn “{}” and teach “{}”. Suggest a time on Swaps.",
            swap.owner, swap.learn, swap.teach
        );
        let _ = state.db.add_notification(swap.requester_id, &message, "/swaps");
    }
    Redirect::to("/swaps").into_response()
}

// the flyer owner says no, with an optional reason
pub async fn decline_swap(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<i64>, Form(form): Form<AnswerForm>) -> Response {
    let (user, swap) = match load(&state, &headers, id) {
        Ok(found) => found,
        Err(response) => return response,
    };
    if swap.owner_id != user.id {
        return (StatusCode::FORBIDDEN, format!("Only {} can answer this request.", swap.owner)).into_response();
    }
    let reply = form.reply.trim();
    if reply.chars().count() > MAX_REPLY {
        return (StatusCode::BAD_REQUEST, format!("Keep the reason under {MAX_REPLY} characters.")).into_response();
    }
    if state.db.answer_swap(id, user.id, false, reply).unwrap_or(false) {
        let mut message = format!("{} declined your swap request for “{}”.", swap.owner, swap.flyer_title);
        if !reply.is_empty() {
            message.push_str(&format!(" They said: “{reply}”"));
        }
        let _ = state.db.add_notification(swap.requester_id, &message, "/swaps");
    }
    Redirect::to("/swaps").into_response()
}

// take back a pending request (the person who asked), or call off an accepted or scheduled swap (either person)
pub async fn cancel_swap(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<i64>, Form(form): Form<AnswerForm>) -> Response {
    let (user, swap) = match load(&state, &headers, id) {
        Ok(found) => found,
        Err(response) => return response,
    };
    if swap.status == "pending" && swap.requester_id != user.id {
        return (StatusCode::FORBIDDEN, format!("Only {} can cancel this request. You can decline it.", swap.requester)).into_response();
    }
    if state.db.cancel_swap(id, user.id).unwrap_or(false) {
        let (to, _) = other_person(&swap, &user);
        let message = if swap.status == "pending" {
            format!("{} cancelled their swap request for “{}”.", user.username, swap.flyer_title)
        } else {
            format!("{} called off your “{}” swap.", user.username, swap.flyer_title)
        };
        let _ = state.db.add_notification(to, &message, "/swaps");
    }
    if form.back == "flyer" {
        Redirect::to(&format!("/flyers/{}", swap.flyer_id)).into_response()
    } else {
        Redirect::to("/swaps").into_response()
    }
}

#[derive(Deserialize)]
// suggest or change when and where to meet
pub struct TimeForm {
    #[serde(default)]
    date: String,
    #[serde(default)]
    time: String,
    #[serde(default)]
    place: String,
    // minutes from the person's local time to UTC, filled in by the page
    #[serde(default)]
    tz: String,
}

// suggest a time and place, or change it. the other person confirms it after
pub async fn schedule_swap(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<i64>, Form(form): Form<TimeForm>) -> Response {
    let (user, swap) = match load(&state, &headers, id) {
        Ok(found) => found,
        Err(response) => return response,
    };
    if !matches!(swap.status.as_str(), "accepted" | "scheduled") {
        return Redirect::to("/swaps").into_response();
    }
    let date = form.date.trim();
    let time = form.time.trim();
    let place = form.place.trim();
    let meet_at = format!("{date} {}", time.get(..5).unwrap_or(time));
    // without the page's script we don't know their time zone, so give them the benefit of the doubt
    let offset = form.tz.trim().parse::<i64>().unwrap_or(720).clamp(-840, 840);

    let error = match state.db.is_future(&meet_at, offset) {
        _ if date.is_empty() || time.is_empty() => Some("Pick a date and a time.".to_string()),
        Ok(None) | Err(_) => Some("That isn't a real date and time.".to_string()),
        Ok(Some(false)) => Some("That time has already passed. Pick one in the future.".to_string()),
        Ok(Some(true)) if place.chars().count() < 2 || place.chars().count() > MAX_PLACE => {
            Some(format!("Say where you'll meet, or paste a video call link (up to {MAX_PLACE} characters)."))
        }
        Ok(Some(true)) => None,
    };
    if let Some(message) = error {
        let form = vec![("date", form.date), ("time", form.time), ("place", form.place)];
        return swaps_view(&state, user, Some(FormError { status: StatusCode::BAD_REQUEST, swap_id: id, message, form }));
    }

    if state.db.set_swap_time(id, user.id, &meet_at, place).unwrap_or(false) {
        let (to, _) = other_person(&swap, &user);
        let verb = if swap.meet_at.is_empty() { "suggested" } else { "changed" };
        let message = format!(
            "{} {verb} the time for your “{}” swap: {}, {}. Confirm it on Swaps.",
            user.username, swap.flyer_title, crate::models::nice_time(&meet_at), place
        );
        let _ = state.db.add_notification(to, &message, "/swaps");
    }
    Redirect::to(&format!("/swaps#swap-{id}")).into_response()
}

// agree to the time the other person suggested
pub async fn confirm_swap(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<i64>) -> Response {
    let (user, swap) = match load(&state, &headers, id) {
        Ok(found) => found,
        Err(response) => return response,
    };
    if swap.time_by == user.id && swap.status == "accepted" {
        let (_, them) = other_person(&swap, &user);
        return (StatusCode::FORBIDDEN, format!("You suggested this time, so {them} confirms it.")).into_response();
    }
    if state.db.confirm_swap_time(id, user.id).unwrap_or(false) {
        let (to, _) = other_person(&swap, &user);
        let message = format!("{} confirmed your “{}” swap for {}.", user.username, swap.flyer_title, swap.meet_label);
        let _ = state.db.add_notification(to, &message, "/swaps");
    }
    Redirect::to(&format!("/swaps#swap-{id}")).into_response()
}

// mark a scheduled swap as done
pub async fn complete_swap(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<i64>) -> Response {
    let (user, swap) = match load(&state, &headers, id) {
        Ok(found) => found,
        Err(response) => return response,
    };
    if swap.status == "accepted" {
        let error = FormError {
            status: StatusCode::CONFLICT,
            swap_id: id,
            message: "Agree on a time first. Once you've both confirmed it, you can mark the swap complete.".to_string(),
            form: Vec::new(),
        };
        return swaps_view(&state, user, Some(error));
    }
    if state.db.complete_swap(id, user.id).unwrap_or(false) {
        let (to, _) = other_person(&swap, &user);
        let message = format!("{} marked your “{}” swap as complete. Leave them a review.", user.username, swap.flyer_title);
        let _ = state.db.add_notification(to, &message, &format!("/swaps#swap-{id}"));
    }
    Redirect::to(&format!("/swaps#swap-{id}")).into_response()
}

#[derive(Deserialize)]
// stars and a comment after a completed swap
pub struct ReviewForm {
    #[serde(default)]
    stars: String,
    #[serde(default)]
    comment: String,
}

// review the other person after a completed swap
pub async fn review_swap(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<i64>, Form(form): Form<ReviewForm>) -> Response {
    let (user, swap) = match load(&state, &headers, id) {
        Ok(found) => found,
        Err(response) => return response,
    };
    let comment = form.comment.trim();
    let stars = form.stars.trim().parse::<i64>().ok().filter(|s| (1..=5).contains(s));
    let error = if swap.status != "completed" {
        Some((StatusCode::CONFLICT, "You can review a swap once it's complete.".to_string()))
    } else if stars.is_none() {
        Some((StatusCode::BAD_REQUEST, "Pick from 1 to 5 stars.".to_string()))
    } else if comment.chars().count() > MAX_COMMENT {
        Some((StatusCode::BAD_REQUEST, format!("Keep the review under {MAX_COMMENT} characters.")))
    } else {
        None
    };
    if let Some((status, message)) = error {
        let form = vec![("stars", form.stars), ("comment", form.comment)];
        return swaps_view(&state, user, Some(FormError { status, swap_id: id, message, form }));
    }
    let stars = stars.unwrap_or(5);

    // false if they already reviewed it. one review each per swap
    if state.db.add_review(&swap, user.id, stars, comment).unwrap_or(false) {
        let (to, them) = other_person(&swap, &user);
        let message = format!("{} left you a {stars}-star review for your “{}” swap.", user.username, swap.flyer_title);
        let _ = state.db.add_notification(to, &message, &format!("/u/{them}"));
    }
    Redirect::to(&format!("/swaps#swap-{id}")).into_response()
}

// every swap you're part of: waiting on you, upcoming, sent, past
pub async fn swaps_page(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(user) = current_user(&state, &headers) else {
        return Redirect::to("/login").into_response();
    };
    swaps_view(&state, user, None)
}

// build the Swaps page, with a form error on one swap if there is one
fn swaps_view(state: &AppState, user: User, error: Option<FormError>) -> Response {
    let mut ctx = Ctx::default();
    let reviewed = state.db.reviewed_swaps(user.id).unwrap_or_default();
    for mut swap in state.db.swaps_for(user.id).unwrap_or_default() {
        swap.reviewed = reviewed.contains(&swap.id);
        match swap.status.as_str() {
            "pending" if swap.owner_id == user.id => ctx.incoming.push(swap),
            "pending" => ctx.outgoing.push(swap),
            "accepted" | "scheduled" => ctx.accepted.push(swap),
            "completed" => ctx.done.push(swap),
            _ => ctx.past.push(swap),
        }
    }
    // soonest first, swaps with no time yet at the top so they get one
    ctx.accepted.sort_by(|a, b| (!a.meet_at.is_empty(), &a.meet_at).cmp(&(!b.meet_at.is_empty(), &b.meet_at)));

    let mut status = StatusCode::OK;
    if let Some(e) = error {
        status = e.status;
        ctx.error = Some(e.message);
        ctx.focus = e.swap_id;
        ctx.form = e.form.into_iter().map(|(k, v)| (k.to_string(), v)).collect();
    }
    ctx.user = Some(user);
    (status, Html(render(state, "swaps.html", ctx))).into_response()
}
