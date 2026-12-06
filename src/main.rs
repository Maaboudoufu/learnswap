mod db;
mod models;
mod routes;

use axum::{
    Router,
    routing::{get, post},
};
use minijinja::Environment;
use std::sync::Arc;
use tower_http::services::ServeDir;

// state shared with handlers
#[derive(Clone)]
pub struct AppState {
    pub env: Arc<Environment<'static>>,
    pub db: Arc<db::Db>,
}

// start the server
#[tokio::main]
async fn main() {
    // template setup
    let mut env = Environment::new();
    // compile the templates into the binary
    for (name, src) in [
        ("index.html", include_str!("../templates/index.html")),
        ("base.html", include_str!("../templates/base.html")),
        ("signup.html", include_str!("../templates/signup.html")),
        ("login.html", include_str!("../templates/login.html")),
        ("profile.html", include_str!("../templates/profile.html")),
        ("members.html", include_str!("../templates/members.html")),
        ("matches.html", include_str!("../templates/matches.html")),
        ("_flyer.html", include_str!("../templates/_flyer.html")),
        ("board.html", include_str!("../templates/board.html")),
        ("flyer.html", include_str!("../templates/flyer.html")),
        ("flyer_new.html", include_str!("../templates/flyer_new.html")),
        ("my_flyers.html", include_str!("../templates/my_flyers.html")),
        ("notifications.html", include_str!("../templates/notifications.html")),
        ("swaps.html", include_str!("../templates/swaps.html")),
        ("user.html", include_str!("../templates/user.html")),
        ("messages.html", include_str!("../templates/messages.html")),
        ("thread.html", include_str!("../templates/thread.html")),
        ("report_new.html", include_str!("../templates/report_new.html")),
        ("reports.html", include_str!("../templates/reports.html")),
    ] {
        env.add_template(name, src).unwrap();
    }

    // keep the sqlite db in a folder that docker can mount a volume on
    std::fs::create_dir_all("data").unwrap(); // make sure folder exists

    let state = AppState {
        env: Arc::new(env),
        db: Arc::new(db::Db::open("data/learnswap.db").unwrap()),
    };

    // the routes
    let app = Router::new()
        .route("/", get(routes::pages::home_handler))
        .route("/health", get(routes::health::health))
        .route("/signup", get(routes::pages::signup_page).post(routes::auth::signup_post))
        .route("/login", get(routes::pages::login_page).post(routes::auth::login_post))
        .route("/logout", post(routes::auth::logout))
        .route("/profile", get(routes::pages::profile_page).post(routes::pages::profile_post))
        .route("/members", get(routes::pages::members_page))
        .route("/matches", get(routes::pages::matches_page))
        .route("/board", get(routes::flyers::board_page))
        .route("/flyers", post(routes::flyers::create_flyer))
        .route("/flyers/new", get(routes::flyers::new_flyer_page))
        .route("/flyers/{id}", get(routes::flyers::flyer_page))
        .route("/flyers/{id}/publish", post(routes::flyers::publish_flyer))
        .route("/flyers/{id}/unpublish", post(routes::flyers::unpublish_flyer))
        .route("/flyers/{id}/delete", post(routes::flyers::delete_flyer))
        .route("/my-flyers", get(routes::flyers::my_flyers_page))
        .route("/notifications", get(routes::flyers::notifications_page))
        .route("/flyers/{id}/swap", post(routes::swaps::create_swap))
        .route("/swaps", get(routes::swaps::swaps_page))
        .route("/swaps/{id}/accept", post(routes::swaps::accept_swap))
        .route("/swaps/{id}/decline", post(routes::swaps::decline_swap))
        .route("/swaps/{id}/cancel", post(routes::swaps::cancel_swap))
        .route("/swaps/{id}/schedule", post(routes::swaps::schedule_swap))
        .route("/swaps/{id}/confirm", post(routes::swaps::confirm_swap))
        .route("/swaps/{id}/complete", post(routes::swaps::complete_swap))
        .route("/swaps/{id}/review", post(routes::swaps::review_swap))
        .route("/u/{username}", get(routes::pages::user_page))
        .route("/u/{username}/report", get(routes::messages::report_page).post(routes::messages::create_report))
        .route("/reports", get(routes::messages::reports_page))
        .route("/reports/{id}", get(routes::messages::report_detail))
        .route("/messages", get(routes::messages::inbox_page))
        .route("/messages/{username}", get(routes::messages::thread_page).post(routes::messages::send_message))
        .route("/flyers/{id}/edit", get(routes::flyers::edit_flyer_page).post(routes::flyers::edit_flyer))
        .nest_service("/static/images", ServeDir::new("./static/images"))
        .with_state(state);

    // port is hard coded for now
    let listener = tokio::net::TcpListener::bind("0.0.0.0:3000").await.unwrap();

    // go
    axum::serve(listener, app).await.unwrap();
}
