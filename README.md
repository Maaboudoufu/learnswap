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
  publish them to the board, take them down or delete them.
- Browse the board: search, filter by teach/learn, sort, and open any flyer on
  its own page.
- Get matched with people where the trade goes both ways, plus people who line
  up one way. Matching understands similar names, so "Calc II" matches "Calculus".
- Get alerts when someone posts a flyer that matches your skills, or looks at yours.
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
| `GET /my-flyers` | Your flyers, drafts included |
| `GET /notifications` | Your alerts (opening it marks them read) |
| `GET /static/images/*` | Files from `static/images/` |

Templates get compiled into the binary, so you have to restart the server to see
template changes.

## Project layout

```
src/main.rs        Template setup, routes, server start
src/models.rs      User, Flyer and Notification types, skill parsing and matching
src/db.rs          SQLite access (users, sessions, flyers, views, alerts, matches)
src/routes/        Request handlers (pages.rs, auth.rs, flyers.rs, health.rs)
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
