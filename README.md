# LearnSwap

<img width="1497" height="747" alt="image" src="https://github.com/user-attachments/assets/4532d283-f2d7-475e-ac76-d13912b8a9b3" />


LearnSwap is a site where people trade skills.
You list what you can teach and what you want to learn, and LearnSwap pairs you
with someone only if you can each teach the other something.

The server is Rust, using Axum and Tokio. Pages are MiniJinja templates,
tower-http serves the images, and Tailwind loads from a CDN, so there's no
frontend build step.

## Features

- Create an account, then log in and out.
- Set up a profile with the skills you can teach and the ones you want to learn.
- Make flyers for something you can teach or want to learn. Save them as drafts,
  publish them to the board, edit them, take them down or delete them.
- Browse the board: search, filter by teach/learn, sort, and open any flyer on
  its own page.
- Get matched with people where the trade goes both ways, plus people who line
  up one way. Matching understands similar names, so "Calc II" matches "Calculus".
- Ask to swap from anyone's flyer. Pick something from your skills, or choose
  "Something else…" and type anything, since people often know more than their
  profile lists. Only one open request per flyer.
- The flyer owner accepts or declines (with an optional reason), and the person
  who asked can cancel while it's pending. Everything is on the Swaps page.
- Once accepted, one person suggests a date, time and place (or a video call
  link) and the other confirms it. Times in the past are rejected. Either person
  can change the time (it needs confirming again) or call the swap off.
- After meeting, either person marks the swap complete. It moves to Past swaps.
- Each person can leave the other one review: 1 to 5 stars and an optional comment.
- Every member has a public page (`/u/name`) with their skills, flyers, star
  rating, completed swaps and reviews.
- Message anyone, whether or not your skills match, to work out a trade or share
  a meeting link. Unread messages show in the nav.
- Report a member (harassment, spam, no-show and so on). You get a report ID and
  status, and the same open report can't be sent twice.
- Get alerts for swap requests and answers, when someone posts a flyer that
  matches your skills, or when someone looks at yours.
- Browse and search other members.
- Everything is saved in a SQLite database (`data/learnswap.db`).

## Run locally

Requires [Rust](https://rustup.rs) 1.85+.

```bash
cargo run
```

Then open <http://localhost:3000>. The port is hard-coded in `src/main.rs` for now.

| Route | Returns |
| --- | --- |
| `GET /` | Homepage (`templates/index.html`) |
| `GET /health` | Plain-text health check |
| `GET /signup` `POST /signup` | Create an account |
| `GET /login` `POST /login` | Log in |
| `POST /logout` | Log out |
| `GET /profile` `POST /profile` | View and edit your skills |
| `GET /members` | Browse and search members |
| `GET /matches` | See people you can trade with |
| `GET /board` | All published flyers (`?q=`, `?kind=offer\|request`, `?sort=oldest\|popular\|for-you`) |
| `GET /flyers/new` `POST /flyers` | Make a flyer (draft or published) |
| `GET /flyers/{id}` | One flyer |
| `POST /flyers/{id}/publish` `/unpublish` `/delete` | Owner actions on a flyer |
| `GET /flyers/{id}/edit` `POST /flyers/{id}/edit` | Edit your flyer |
| `POST /flyers/{id}/swap` | Ask the flyer's owner to swap |
| `GET /swaps` | Your swap requests, sent and received |
| `POST /swaps/{id}/accept` `/decline` | The flyer owner answers a request |
| `POST /swaps/{id}/cancel` | Take back a pending request, or call off an accepted swap |
| `POST /swaps/{id}/schedule` | Suggest or change the time and place |
| `POST /swaps/{id}/confirm` | Agree to the time the other person suggested |
| `POST /swaps/{id}/complete` | Mark a scheduled swap as done |
| `POST /swaps/{id}/review` | Leave 1 to 5 stars and a comment after a completed swap |
| `GET /u/{username}` | A member's public page with their reviews |
| `GET /messages` | Your conversations |
| `GET /messages/{username}` `POST /messages/{username}` | Read and send messages with one person |
| `GET /u/{username}/report` `POST /u/{username}/report` | Report a member |
| `GET /reports` `GET /reports/{id}` | Reports you've sent, with their ID and status |
| `GET /my-flyers` | Your flyers, drafts included |
| `GET /notifications` | Your alerts (opening it marks them read) |
| `GET /static/images/*` | Files from `static/images/` |

Templates get compiled into the binary, so you have to restart the server to see
template changes.

## Project layout

```
src/main.rs        Template setup, routes, server start
src/models.rs      User, Flyer, Swap, Review, Message, Report and Notification types, skill matching
src/db.rs          SQLite access (users, sessions, flyers, swaps, reviews, messages, reports, alerts)
src/routes/        Request handlers (pages, auth, flyers, swaps, messages + reports, health)
templates/         HTML templates
static/images/     Images
Dockerfile         Multi-stage build
.github/workflows/ CI: build + test, Docker publish to GHCR, CodeQL, dependency review
```

## Docker

```bash
docker build -t learnswap .
docker run -d -p 80:3000 -v learnswap-data:/app/data learnswap
```

## Docker Compose

```bash
docker compose up -d
```

## Kubernetes

```bash
kubectl apply -f kubernetes.yaml
```
