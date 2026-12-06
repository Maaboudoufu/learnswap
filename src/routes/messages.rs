use super::{current_user, render, Ctx};
use crate::{
    AppState,
    models::{category_label, Report, User, REPORT_CATEGORIES},
};
use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{Html, IntoResponse, Redirect, Response},
    Form,
};
use serde::Deserialize;

// longest message, and the shortest and longest report description
const MAX_MESSAGE: usize = 1000;
const MIN_REPORT: usize = 5;
const MAX_REPORT: usize = 1000;

// the logged in user and the member named in the url. Err is the response to send instead
fn user_and_member(state: &AppState, headers: &HeaderMap, username: &str) -> Result<(User, User), Response> {
    let Some(user) = current_user(state, headers) else {
        return Err(Redirect::to("/login").into_response());
    };
    match state.db.find_user_by_username(username).unwrap_or(None) {
        Some(member) => Ok((user, member)),
        None => {
            let ctx = Ctx { user: Some(user), ..Default::default() };
            Err((StatusCode::NOT_FOUND, Html(render(state, "user.html", ctx))).into_response())
        }
    }
}

// your inbox: everyone you've talked to
pub async fn inbox_page(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(user) = current_user(&state, &headers) else {
        return Redirect::to("/login").into_response();
    };
    let conversations = state.db.conversations_for(user.id).unwrap_or_default();
    let ctx = Ctx { user: Some(user), conversations, ..Default::default() };
    Html(render(&state, "messages.html", ctx)).into_response()
}

// one conversation. opening it marks their messages as read
pub async fn thread_page(State(state): State<AppState>, headers: HeaderMap, Path(username): Path<String>) -> Response {
    let (user, partner) = match user_and_member(&state, &headers, &username) {
        Ok(found) => found,
        Err(response) => return response,
    };
    if partner.id == user.id {
        return Redirect::to("/messages").into_response();
    }
    show_thread(&state, user, partner, StatusCode::OK, None, String::new())
}

// build the conversation page, with an error and the unsent text if sending failed
fn show_thread(state: &AppState, user: User, partner: User, status: StatusCode, error: Option<String>, draft: String) -> Response {
    let messages = state.db.conversation(user.id, partner.id).unwrap_or_default();
    let _ = state.db.mark_messages_read(user.id, partner.id);
    let ctx = Ctx { user: Some(user), partner: Some(partner), messages, error, note: draft, ..Default::default() };
    (status, Html(render(state, "thread.html", ctx))).into_response()
}

#[derive(Deserialize)]
// the box at the bottom of a conversation
pub struct MessageForm {
    #[serde(default)]
    body: String,
}

// send a message
pub async fn send_message(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(username): Path<String>,
    Form(form): Form<MessageForm>,
) -> Response {
    let (user, partner) = match user_and_member(&state, &headers, &username) {
        Ok(found) => found,
        Err(response) => return response,
    };
    if partner.id == user.id {
        return (StatusCode::BAD_REQUEST, "You can't message yourself.").into_response();
    }
    // keep line breaks, but a message of only spaces counts as empty
    let body = form.body.trim();
    let error = if body.is_empty() {
        Some("Type a message first.".to_string())
    } else if body.chars().count() > MAX_MESSAGE {
        Some(format!("Keep messages under {MAX_MESSAGE} characters."))
    } else {
        None
    };
    if let Some(error) = error {
        return show_thread(&state, user, partner, StatusCode::BAD_REQUEST, Some(error), form.body);
    }
    if state.db.send_message(user.id, partner.id, body).is_err() {
        return show_thread(&state, user, partner, StatusCode::INTERNAL_SERVER_ERROR, Some("Couldn't send that. Try again.".to_string()), form.body);
    }
    Redirect::to(&format!("/messages/{}#latest", partner.username)).into_response()
}

// the form to report someone
pub async fn report_page(State(state): State<AppState>, headers: HeaderMap, Path(username): Path<String>) -> Response {
    let (user, member) = match user_and_member(&state, &headers, &username) {
        Ok(found) => found,
        Err(response) => return response,
    };
    if member.id == user.id {
        return Redirect::to("/reports").into_response();
    }
    show_report_form(&state, user, member, StatusCode::OK, None, Report::default())
}

// build the report form, with an error and what they typed if it didn't go through
fn show_report_form(state: &AppState, user: User, member: User, status: StatusCode, error: Option<String>, draft: Report) -> Response {
    let ctx = Ctx {
        user: Some(user),
        profile: Some(member),
        categories: REPORT_CATEGORIES.to_vec(),
        report: Some(draft),
        error,
        ..Default::default()
    };
    (status, Html(render(state, "report_new.html", ctx))).into_response()
}

#[derive(Deserialize)]
// a report about someone
pub struct ReportForm {
    #[serde(default)]
    category: String,
    #[serde(default)]
    details: String,
}

// file a report
pub async fn create_report(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(username): Path<String>,
    Form(form): Form<ReportForm>,
) -> Response {
    let (user, member) = match user_and_member(&state, &headers, &username) {
        Ok(found) => found,
        Err(response) => return response,
    };
    let details = form.details.trim().to_string();
    let known = REPORT_CATEGORIES.iter().any(|(value, _)| *value == form.category);
    let error = if member.id == user.id {
        Some((StatusCode::BAD_REQUEST, "You can't report yourself.".to_string()))
    } else if !known {
        Some((StatusCode::BAD_REQUEST, "Pick what happened.".to_string()))
    } else if details.chars().count() < MIN_REPORT || details.chars().count() > MAX_REPORT {
        Some((StatusCode::BAD_REQUEST, format!("Describe what happened ({MIN_REPORT} to {MAX_REPORT} characters).")))
    } else {
        None
    };
    let draft = Report { category: form.category.clone(), details: form.details.clone(), ..Default::default() };
    if let Some((status, error)) = error {
        return show_report_form(&state, user, member, status, Some(error), draft);
    }

    match state.db.create_report(user.id, member.id, &form.category, &details) {
        Ok(Ok(id)) => Redirect::to(&format!("/reports/{id}")).into_response(),
        Ok(Err(open_id)) => {
            let error = format!(
                "You already reported {} for “{}”. Report #{open_id} is still open, so we'll look at that one.",
                member.username,
                category_label(&form.category)
            );
            show_report_form(&state, user, member, StatusCode::CONFLICT, Some(error), draft)
        }
        Err(_) => show_report_form(&state, user, member, StatusCode::INTERNAL_SERVER_ERROR, Some("Couldn't send the report. Try again.".to_string()), draft),
    }
}

// reports you've filed
pub async fn reports_page(State(state): State<AppState>, headers: HeaderMap) -> Response {
    show_reports(&state, &headers, None)
}

// one of your reports, shown at the top of the list. other people's reports don't exist for you
pub async fn report_detail(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<i64>) -> Response {
    show_reports(&state, &headers, Some(id))
}

fn show_reports(state: &AppState, headers: &HeaderMap, id: Option<i64>) -> Response {
    let Some(user) = current_user(state, headers) else {
        return Redirect::to("/login").into_response();
    };
    let reports = state.db.reports_by(user.id).unwrap_or_default();
    let report = match id {
        Some(id) => match reports.iter().find(|r| r.id == id) {
            Some(r) => Some(r.clone()),
            None => return (StatusCode::NOT_FOUND, "report not found").into_response(),
        },
        None => None,
    };
    let ctx = Ctx { user: Some(user), reports, report, ..Default::default() };
    Html(render(state, "reports.html", ctx)).into_response()
}
