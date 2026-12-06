use crate::models::{category_label, matching_skills, nice_time, parse_skills, shorten, skills_match, Conversation, Flyer, Message, Notification, Report, Review, Swap, Trade, User};
use rusqlite::{params, Connection, OptionalExtension, Result as SqlResult};
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

// the tables we need
const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS users (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    username TEXT UNIQUE NOT NULL,
    password_hash TEXT NOT NULL,
    teach TEXT NOT NULL DEFAULT '',
    want TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE IF NOT EXISTS sessions (
    token TEXT PRIMARY KEY,
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE IF NOT EXISTS flyers (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    kind TEXT NOT NULL,
    title TEXT NOT NULL,
    details TEXT NOT NULL DEFAULT '',
    color TEXT NOT NULL DEFAULT 'mint',
    published INTEGER NOT NULL DEFAULT 0,
    published_at TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE IF NOT EXISTS flyer_views (
    flyer_id INTEGER NOT NULL REFERENCES flyers(id) ON DELETE CASCADE,
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    PRIMARY KEY (flyer_id, user_id)
);
CREATE TABLE IF NOT EXISTS notifications (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    message TEXT NOT NULL,
    link TEXT NOT NULL,
    read INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE IF NOT EXISTS swaps (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    flyer_id INTEGER NOT NULL,
    flyer_title TEXT NOT NULL,
    requester_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    owner_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    learn TEXT NOT NULL,
    teach TEXT NOT NULL,
    note TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'pending',
    reply TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    meet_at TEXT NOT NULL DEFAULT '',
    place TEXT NOT NULL DEFAULT '',
    time_by INTEGER NOT NULL DEFAULT 0,
    time_ok INTEGER NOT NULL DEFAULT 0,
    completed_at TEXT NOT NULL DEFAULT ''
);
CREATE TABLE IF NOT EXISTS reviews (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    swap_id INTEGER NOT NULL,
    reviewer_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    reviewee_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    stars INTEGER NOT NULL CHECK (stars BETWEEN 1 AND 5),
    comment TEXT NOT NULL DEFAULT '',
    skill TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE (swap_id, reviewer_id)
);
CREATE TABLE IF NOT EXISTS messages (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    sender_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    recipient_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    body TEXT NOT NULL,
    read INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE IF NOT EXISTS reports (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    reporter_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    reported_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    category TEXT NOT NULL,
    details TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'open',
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
";

// swap columns added after the swaps table first shipped, so older databases get them too
const SWAP_UPGRADES: [(&str, &str); 5] = [
    ("meet_at", "TEXT NOT NULL DEFAULT ''"),
    ("place", "TEXT NOT NULL DEFAULT ''"),
    ("time_by", "INTEGER NOT NULL DEFAULT 0"),
    ("time_ok", "INTEGER NOT NULL DEFAULT 0"),
    ("completed_at", "TEXT NOT NULL DEFAULT ''"),
];

// the columns every swap query reads, in the order row_to_swap expects
const SWAP_SELECT: &str = "
SELECT s.id, s.flyer_id, s.flyer_title, s.requester_id, r.username, s.owner_id, o.username,
       s.learn, s.teach, s.note, s.status, s.reply, s.created_at,
       s.meet_at, s.place, s.time_by, s.time_ok, s.completed_at
FROM swaps s JOIN users r ON r.id = s.requester_id JOIN users o ON o.id = s.owner_id";

// the columns every flyer query reads, in the order row_to_flyer expects
const FLYER_SELECT: &str = "
SELECT f.id, f.user_id, u.username, f.kind, f.title, f.details, f.color, f.published,
       (SELECT COUNT(*) FROM flyer_views v WHERE v.flyer_id = f.id), f.created_at
FROM flyers f JOIN users u ON u.id = f.user_id";

// the sqlite wrapper
pub struct Db {
    conn: Mutex<Connection>,
}

impl Db {
    // open the db file and make sure the tables exist
    pub fn open(path: &str) -> SqlResult<Self> {
        let conn = Connection::open(path)?;
        conn.execute_batch(SCHEMA)?;
        // add any swap columns an older database is missing
        let existing: Vec<String> = conn
            .prepare("SELECT name FROM pragma_table_info('swaps')")?
            .query_map([], |row| row.get(0))?
            .collect::<SqlResult<_>>()?;
        for (column, definition) in SWAP_UPGRADES {
            if !existing.iter().any(|c| c == column) {
                conn.execute_batch(&format!("ALTER TABLE swaps ADD COLUMN {column} {definition}"))?;
            }
        }
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    // convert db row into a User
    fn row_to_user(row: &rusqlite::Row) -> SqlResult<User> {
        let teach: String = row.get(3)?;
        let want: String = row.get(4)?;
        Ok(User {
            id: row.get(0)?,
            username: row.get(1)?,
            password_hash: row.get(2)?,
            teach: parse_skills(&teach),
            want: parse_skills(&want),
        })
    }

    // adds a new user to the db
    pub fn create_user(&self, username: &str, password_hash: &str) -> SqlResult<i64> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO users (username, password_hash) VALUES (?1, ?2)",
            [username, password_hash],
        )?;
        Ok(conn.last_insert_rowid())
    }

    // get user by name
    pub fn find_user_by_username(&self, username: &str) -> SqlResult<Option<User>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare("SELECT id, username, password_hash, teach, want FROM users WHERE username = ?1")?;
        let mut rows = stmt.query([username])?;
        match rows.next()? {
            Some(row) => Ok(Some(Self::row_to_user(row)?)),
            None => Ok(None),
        }
    }

    // looks up a user by their id
    pub fn find_user_by_id(&self, id: i64) -> SqlResult<Option<User>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare("SELECT id, username, password_hash, teach, want FROM users WHERE id = ?1")?;
        let mut rows = stmt.query([id])?;
        match rows.next()? {
            Some(row) => Ok(Some(Self::row_to_user(row)?)),
            None => Ok(None),
        }
    }

    // save the new skills
    pub fn update_profile(&self, id: i64, teach: &str, want: &str) -> SqlResult<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE users SET teach = ?1, want = ?2 WHERE id = ?3",
            [teach, want, &id.to_string()],
        )?;
        Ok(())
    }

    // gets all users, optionally filtered by search
    pub fn list_members(&self, query: &str) -> SqlResult<Vec<User>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare("SELECT id, username, password_hash, teach, want FROM users")?;
        let rows = stmt.query_map([], Self::row_to_user)?;
        let mut members = Vec::new();
        for row in rows {
            let user = row?;
            if query.is_empty() {
                members.push(user);
                continue;
            }
            let q = query.to_lowercase();
            let in_name = user.username.to_lowercase().contains(&q);
            let in_skills = user.teach.iter().chain(user.want.iter()).any(|s| s.to_lowercase().contains(&q));
            if in_name || in_skills {
                members.push(user);
            }
        }
        Ok(members)
    }

    // make session for a user
    pub fn create_session(&self, user_id: i64) -> SqlResult<String> {
        let token = uuid::Uuid::new_v4().to_string();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO sessions (token, user_id) VALUES (?1, ?2)",
            [&token, &user_id.to_string()],
        )?;
        Ok(token)
    }

    // get the user from the session token
    pub fn user_by_session(&self, token: &str) -> SqlResult<Option<User>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT u.id, u.username, u.password_hash, u.teach, u.want FROM users u JOIN sessions s ON s.user_id = u.id WHERE s.token = ?1"
        )?;
        let mut rows = stmt.query([token])?;
        match rows.next()? {
            Some(row) => Ok(Some(Self::row_to_user(row)?)),
            None => Ok(None),
        }
    }

    // removes a session
    pub fn delete_session(&self, token: &str) -> SqlResult<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM sessions WHERE token = ?1", [token])?;
        Ok(())
    }

    // people you could trade with: you teach something they want AND they teach something you want
    // both ways trade check
    pub fn find_matches(&self, user: &User) -> SqlResult<Vec<User>> {
        let trades = self.find_trades(user)?;
        Ok(trades
            .into_iter()
            .filter(|t| !t.they_teach.is_empty() && !t.you_teach.is_empty())
            .map(|t| t.user)
            .collect())
    }

    // everyone who lines up with you in at least one direction
    pub fn find_trades(&self, user: &User) -> SqlResult<Vec<Trade>> {
        let sets = self.skill_sets()?;
        let (my_teach, my_want) = sets.get(&user.id).cloned().unwrap_or_default();
        let flyers = self.published_flyers()?;
        let mut trades = Vec::new();
        for other in self.list_members("")? {
            if other.id == user.id {
                continue;
            }
            let (their_teach, their_want) = sets.get(&other.id).cloned().unwrap_or_default();
            let they_teach = matching_skills(&their_teach, &my_want);
            let you_teach = matching_skills(&my_teach, &their_want);
            if they_teach.is_empty() && you_teach.is_empty() {
                continue;
            }
            // their flyers that caused the match
            let their_flyers = flyers
                .iter()
                .filter(|f| f.user_id == other.id)
                .filter(|f| {
                    let wanted = if f.kind == "offer" { &my_want } else { &my_teach };
                    wanted.iter().any(|s| skills_match(&f.title, s))
                })
                .cloned()
                .collect();
            trades.push(Trade { user: other, they_teach, you_teach, flyers: their_flyers });
        }
        Ok(trades)
    }

    // what each user teaches and wants: profile skills plus their published flyers
    pub fn skill_sets(&self) -> SqlResult<HashMap<i64, (Vec<String>, Vec<String>)>> {
        let mut sets = HashMap::new();
        for user in self.list_members("")? {
            sets.insert(user.id, (user.teach, user.want));
        }
        for flyer in self.published_flyers()? {
            if let Some((teach, want)) = sets.get_mut(&flyer.user_id) {
                if flyer.kind == "offer" {
                    teach.push(flyer.title);
                } else {
                    want.push(flyer.title);
                }
            }
        }
        Ok(sets)
    }

    // convert db row into a Flyer
    fn row_to_flyer(row: &rusqlite::Row) -> SqlResult<Flyer> {
        let title: String = row.get(4)?;
        let username: String = row.get(2)?;
        Ok(Flyer {
            id: row.get(0)?,
            user_id: row.get(1)?,
            tab_label: format!("{} · {}", shorten(&title, 11), shorten(&username, 7)),
            username,
            kind: row.get(3)?,
            title,
            details: row.get(5)?,
            color: row.get(6)?,
            published: row.get(7)?,
            views: row.get(8)?,
            created_at: row.get(9)?,
            match_note: String::new(),
        })
    }

    // make a flyer, as a draft or straight onto the board
    pub fn create_flyer(&self, user_id: i64, kind: &str, title: &str, details: &str, color: &str) -> SqlResult<i64> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO flyers (user_id, kind, title, details, color) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![user_id, kind, title, details, color],
        )?;
        Ok(conn.last_insert_rowid())
    }

    // one flyer, published or not
    pub fn flyer_by_id(&self, id: i64) -> SqlResult<Option<Flyer>> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(&format!("{FLYER_SELECT} WHERE f.id = ?1"), [id], Self::row_to_flyer)
            .optional()
    }

    // a user's own flyers, drafts included
    pub fn flyers_by_user(&self, user_id: i64) -> SqlResult<Vec<Flyer>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(&format!("{FLYER_SELECT} WHERE f.user_id = ?1 ORDER BY f.id DESC"))?;
        let rows = stmt.query_map([user_id], Self::row_to_flyer)?;
        rows.collect()
    }

    // everything on the board, newest first
    pub fn published_flyers(&self) -> SqlResult<Vec<Flyer>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(&format!(
            "{FLYER_SELECT} WHERE f.published = 1 ORDER BY f.published_at DESC, f.id DESC"
        ))?;
        let rows = stmt.query_map([], Self::row_to_flyer)?;
        rows.collect()
    }

    // put a flyer on the board. None if it isn't theirs, Some(true) the first time it goes up
    pub fn publish_flyer(&self, id: i64, user_id: i64) -> SqlResult<Option<bool>> {
        let conn = self.conn.lock().unwrap();
        let first_time: Option<bool> = conn
            .query_row(
                "SELECT published_at IS NULL FROM flyers WHERE id = ?1 AND user_id = ?2",
                [id, user_id],
                |row| row.get(0),
            )
            .optional()?;
        if first_time.is_some() {
            conn.execute(
                "UPDATE flyers SET published = 1, published_at = COALESCE(published_at, datetime('now')) WHERE id = ?1",
                [id],
            )?;
        }
        Ok(first_time)
    }

    // take a flyer off the board, keeping it as a draft. false if it isn't theirs
    pub fn unpublish_flyer(&self, id: i64, user_id: i64) -> SqlResult<bool> {
        let conn = self.conn.lock().unwrap();
        let changed = conn.execute("UPDATE flyers SET published = 0 WHERE id = ?1 AND user_id = ?2", [id, user_id])?;
        Ok(changed > 0)
    }

    // delete a flyer for good. false if it isn't theirs
    pub fn delete_flyer(&self, id: i64, user_id: i64) -> SqlResult<bool> {
        let conn = self.conn.lock().unwrap();
        let changed = conn.execute("DELETE FROM flyers WHERE id = ?1 AND user_id = ?2", [id, user_id])?;
        if changed > 0 {
            // sqlite doesn't cascade unless foreign keys are switched on
            conn.execute("DELETE FROM flyer_views WHERE flyer_id = ?1", [id])?;
        }
        Ok(changed > 0)
    }

    // remember that someone looked at a flyer. true the first time they see it
    pub fn record_view(&self, flyer_id: i64, user_id: i64) -> SqlResult<bool> {
        let conn = self.conn.lock().unwrap();
        let added = conn.execute(
            "INSERT OR IGNORE INTO flyer_views (flyer_id, user_id) VALUES (?1, ?2)",
            [flyer_id, user_id],
        )?;
        Ok(added > 0)
    }

    // send someone an alert
    pub fn add_notification(&self, user_id: i64, message: &str, link: &str) -> SqlResult<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO notifications (user_id, message, link) VALUES (?1, ?2, ?3)",
            params![user_id, message, link],
        )?;
        Ok(())
    }

    // a user's latest alerts
    pub fn notifications_for(&self, user_id: i64) -> SqlResult<Vec<Notification>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, message, link, read, created_at FROM notifications WHERE user_id = ?1 ORDER BY id DESC LIMIT 50",
        )?;
        let rows = stmt.query_map([user_id], |row| {
            Ok(Notification {
                id: row.get(0)?,
                message: row.get(1)?,
                link: row.get(2)?,
                read: row.get(3)?,
                created_at: row.get(4)?,
            })
        })?;
        rows.collect()
    }

    // how many alerts they haven't seen
    pub fn unread_count(&self, user_id: i64) -> SqlResult<i64> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT COUNT(*) FROM notifications WHERE user_id = ?1 AND read = 0",
            [user_id],
            |row| row.get(0),
        )
    }

    // mark every alert as seen
    pub fn mark_all_read(&self, user_id: i64) -> SqlResult<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("UPDATE notifications SET read = 1 WHERE user_id = ?1", [user_id])?;
        Ok(())
    }

    // convert db row into a Swap
    fn row_to_swap(row: &rusqlite::Row) -> SqlResult<Swap> {
        Ok(Swap {
            id: row.get(0)?,
            flyer_id: row.get(1)?,
            flyer_title: row.get(2)?,
            requester_id: row.get(3)?,
            requester: row.get(4)?,
            owner_id: row.get(5)?,
            owner: row.get(6)?,
            learn: row.get(7)?,
            teach: row.get(8)?,
            note: row.get(9)?,
            status: row.get(10)?,
            reply: row.get(11)?,
            created_at: row.get(12)?,
            meet_label: nice_time(&row.get::<_, String>(13)?),
            meet_at: row.get(13)?,
            place: row.get(14)?,
            time_by: row.get(15)?,
            time_ok: row.get(16)?,
            completed_at: row.get(17)?,
            reviewed: false,
        })
    }

    // send a swap request. None if they already have one open on this flyer
    pub fn create_swap(&self, flyer: &Flyer, requester_id: i64, learn: &str, teach: &str, note: &str) -> SqlResult<Option<i64>> {
        let conn = self.conn.lock().unwrap();
        // one open request per flyer per person, so it can't be sent twice
        let open: i64 = conn.query_row(
            "SELECT COUNT(*) FROM swaps WHERE flyer_id = ?1 AND requester_id = ?2 AND status IN ('pending', 'accepted', 'scheduled')",
            [flyer.id, requester_id],
            |row| row.get(0),
        )?;
        if open > 0 {
            return Ok(None);
        }
        conn.execute(
            "INSERT INTO swaps (flyer_id, flyer_title, requester_id, owner_id, learn, teach, note) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![flyer.id, flyer.title, requester_id, flyer.user_id, learn, teach, note],
        )?;
        Ok(Some(conn.last_insert_rowid()))
    }

    // one swap
    pub fn swap_by_id(&self, id: i64) -> SqlResult<Option<Swap>> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(&format!("{SWAP_SELECT} WHERE s.id = ?1"), [id], Self::row_to_swap)
            .optional()
    }

    // the request someone has open on a flyer, if any
    pub fn open_swap_for(&self, flyer_id: i64, requester_id: i64) -> SqlResult<Option<Swap>> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            &format!("{SWAP_SELECT} WHERE s.flyer_id = ?1 AND s.requester_id = ?2 AND s.status IN ('pending', 'accepted', 'scheduled') ORDER BY s.id DESC LIMIT 1"),
            [flyer_id, requester_id],
            Self::row_to_swap,
        )
        .optional()
    }

    // every swap someone is part of, newest first
    pub fn swaps_for(&self, user_id: i64) -> SqlResult<Vec<Swap>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(&format!("{SWAP_SELECT} WHERE s.requester_id = ?1 OR s.owner_id = ?1 ORDER BY s.id DESC"))?;
        let rows = stmt.query_map([user_id], Self::row_to_swap)?;
        rows.collect()
    }

    // how many requests are waiting on a flyer's owner
    pub fn pending_count_for_flyer(&self, flyer_id: i64) -> SqlResult<i64> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT COUNT(*) FROM swaps WHERE flyer_id = ?1 AND status = 'pending'",
            [flyer_id],
            |row| row.get(0),
        )
    }

    // how many swaps are waiting on this user: requests to answer, and times to confirm
    pub fn waiting_count(&self, user_id: i64) -> SqlResult<i64> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT COUNT(*) FROM swaps WHERE
                (owner_id = ?1 AND status = 'pending')
                OR (status = 'accepted' AND meet_at != '' AND time_by != ?1 AND (requester_id = ?1 OR owner_id = ?1))",
            [user_id],
            |row| row.get(0),
        )
    }

    // the owner answers a pending request. false if it isn't theirs or isn't pending any more
    pub fn answer_swap(&self, id: i64, owner_id: i64, accept: bool, reply: &str) -> SqlResult<bool> {
        let conn = self.conn.lock().unwrap();
        let status = if accept { "accepted" } else { "declined" };
        let changed = conn.execute(
            "UPDATE swaps SET status = ?1, reply = ?2 WHERE id = ?3 AND owner_id = ?4 AND status = 'pending'",
            params![status, reply, id, owner_id],
        )?;
        Ok(changed > 0)
    }

    // call off a swap. the requester can take back a pending request, and either person can
    // call off an accepted or scheduled one. false if they aren't allowed or it's already over
    pub fn cancel_swap(&self, id: i64, user_id: i64) -> SqlResult<bool> {
        let conn = self.conn.lock().unwrap();
        let changed = conn.execute(
            "UPDATE swaps SET status = 'cancelled' WHERE id = ?1 AND (
                (status = 'pending' AND requester_id = ?2)
                OR (status IN ('accepted', 'scheduled') AND (requester_id = ?2 OR owner_id = ?2)))",
            [id, user_id],
        )?;
        Ok(changed > 0)
    }

    // suggest a time and place, or change one. the other person has to confirm it again after.
    // false if they aren't in the swap or it isn't accepted or scheduled
    pub fn set_swap_time(&self, id: i64, user_id: i64, meet_at: &str, place: &str) -> SqlResult<bool> {
        let conn = self.conn.lock().unwrap();
        let changed = conn.execute(
            "UPDATE swaps SET meet_at = ?1, place = ?2, time_by = ?3, time_ok = 0, status = 'accepted'
             WHERE id = ?4 AND status IN ('accepted', 'scheduled') AND (requester_id = ?3 OR owner_id = ?3)",
            params![meet_at, place, user_id, id],
        )?;
        Ok(changed > 0)
    }

    // the other person agrees to the suggested time. false unless there's a time they didn't suggest
    pub fn confirm_swap_time(&self, id: i64, user_id: i64) -> SqlResult<bool> {
        let conn = self.conn.lock().unwrap();
        let changed = conn.execute(
            "UPDATE swaps SET time_ok = 1, status = 'scheduled'
             WHERE id = ?1 AND status = 'accepted' AND meet_at != '' AND time_by != ?2
               AND (requester_id = ?2 OR owner_id = ?2)",
            [id, user_id],
        )?;
        Ok(changed > 0)
    }

    // mark a scheduled swap as done. false if they aren't in it or it isn't scheduled
    pub fn complete_swap(&self, id: i64, user_id: i64) -> SqlResult<bool> {
        let conn = self.conn.lock().unwrap();
        let changed = conn.execute(
            "UPDATE swaps SET status = 'completed', completed_at = datetime('now')
             WHERE id = ?1 AND status = 'scheduled' AND (requester_id = ?2 OR owner_id = ?2)",
            [id, user_id],
        )?;
        Ok(changed > 0)
    }

    // is "YYYY-MM-DD HH:MM" a real date and time still ahead? offset_minutes turns the person's
    // local time into UTC (what javascript's getTimezoneOffset gives). None if it isn't a real date
    pub fn is_future(&self, meet_at: &str, offset_minutes: i64) -> SqlResult<Option<bool>> {
        let conn = self.conn.lock().unwrap();
        // sqlite quietly rolls dates like Feb 31 over, so check it comes back unchanged
        conn.query_row(
            "SELECT CASE WHEN datetime(?1) IS NULL OR datetime(?1) != ?1 || ':00' THEN NULL
                    ELSE datetime(?1, ?2) > datetime('now') END",
            params![meet_at, format!("{offset_minutes} minutes")],
            |row| row.get(0),
        )
    }

    // leave a review on a completed swap. false if they've already reviewed it or stars aren't 1 to 5
    pub fn add_review(&self, swap: &Swap, reviewer_id: i64, stars: i64, comment: &str) -> SqlResult<bool> {
        if !(1..=5).contains(&stars) {
            return Ok(false);
        }
        let conn = self.conn.lock().unwrap();
        // the other person, and the skill they taught
        let (reviewee_id, skill) = if reviewer_id == swap.requester_id {
            (swap.owner_id, &swap.learn)
        } else {
            (swap.requester_id, &swap.teach)
        };
        let added = conn.execute(
            "INSERT OR IGNORE INTO reviews (swap_id, reviewer_id, reviewee_id, stars, comment, skill) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![swap.id, reviewer_id, reviewee_id, stars, comment, skill],
        )?;
        Ok(added > 0)
    }

    // reviews someone has received, newest first
    pub fn reviews_for(&self, user_id: i64) -> SqlResult<Vec<Review>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT v.id, v.swap_id, a.username, b.username, v.stars, v.comment, v.skill, v.created_at
             FROM reviews v JOIN users a ON a.id = v.reviewer_id JOIN users b ON b.id = v.reviewee_id
             WHERE v.reviewee_id = ?1 ORDER BY v.id DESC",
        )?;
        let rows = stmt.query_map([user_id], |row| {
            Ok(Review {
                id: row.get(0)?,
                swap_id: row.get(1)?,
                reviewer: row.get(2)?,
                reviewee: row.get(3)?,
                stars: row.get(4)?,
                comment: row.get(5)?,
                skill: row.get(6)?,
                created_at: row.get(7)?,
            })
        })?;
        rows.collect()
    }

    // the swaps someone has already reviewed
    pub fn reviewed_swaps(&self, reviewer_id: i64) -> SqlResult<HashSet<i64>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare("SELECT swap_id FROM reviews WHERE reviewer_id = ?1")?;
        let rows = stmt.query_map([reviewer_id], |row| row.get(0))?;
        rows.collect()
    }

    // how many swaps someone has finished
    pub fn completed_count(&self, user_id: i64) -> SqlResult<i64> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT COUNT(*) FROM swaps WHERE status = 'completed' AND (requester_id = ?1 OR owner_id = ?1)",
            [user_id],
            |row| row.get(0),
        )
    }

    // change a flyer's words, kind or paper. false if it isn't theirs
    pub fn update_flyer(&self, id: i64, user_id: i64, kind: &str, title: &str, details: &str, color: &str) -> SqlResult<bool> {
        let conn = self.conn.lock().unwrap();
        let changed = conn.execute(
            "UPDATE flyers SET kind = ?1, title = ?2, details = ?3, color = ?4 WHERE id = ?5 AND user_id = ?6",
            params![kind, title, details, color, id, user_id],
        )?;
        Ok(changed > 0)
    }

    // send a message
    pub fn send_message(&self, sender_id: i64, recipient_id: i64, body: &str) -> SqlResult<i64> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO messages (sender_id, recipient_id, body) VALUES (?1, ?2, ?3)",
            params![sender_id, recipient_id, body],
        )?;
        Ok(conn.last_insert_rowid())
    }

    // every message between two people, oldest first
    pub fn conversation(&self, user_id: i64, other_id: i64) -> SqlResult<Vec<Message>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT m.id, m.sender_id, u.username, m.body, m.created_at FROM messages m JOIN users u ON u.id = m.sender_id
             WHERE (m.sender_id = ?1 AND m.recipient_id = ?2) OR (m.sender_id = ?2 AND m.recipient_id = ?1)
             ORDER BY m.id",
        )?;
        let rows = stmt.query_map([user_id, other_id], |row| {
            let sender_id: i64 = row.get(1)?;
            Ok(Message {
                id: row.get(0)?,
                sender_id,
                sender: row.get(2)?,
                body: row.get(3)?,
                created_at: row.get(4)?,
                mine: sender_id == user_id,
            })
        })?;
        rows.collect()
    }

    // mark everything someone sent you as read
    pub fn mark_messages_read(&self, user_id: i64, other_id: i64) -> SqlResult<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE messages SET read = 1 WHERE recipient_id = ?1 AND sender_id = ?2",
            [user_id, other_id],
        )?;
        Ok(())
    }

    // your inbox: one row per person, latest conversation first
    pub fn conversations_for(&self, user_id: i64) -> SqlResult<Vec<Conversation>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT u.username, m.body, m.created_at, m.sender_id = ?1,
                    (SELECT COUNT(*) FROM messages x WHERE x.sender_id = t.other_id AND x.recipient_id = ?1 AND x.read = 0)
             FROM (SELECT CASE WHEN sender_id = ?1 THEN recipient_id ELSE sender_id END AS other_id, MAX(id) AS last_id
                   FROM messages WHERE sender_id = ?1 OR recipient_id = ?1 GROUP BY other_id) t
             JOIN messages m ON m.id = t.last_id JOIN users u ON u.id = t.other_id
             ORDER BY m.id DESC",
        )?;
        let rows = stmt.query_map([user_id], |row| {
            let body: String = row.get(1)?;
            Ok(Conversation {
                username: row.get(0)?,
                last: shorten(&body.replace('\n', " "), 90),
                last_at: row.get(2)?,
                last_mine: row.get(3)?,
                unread: row.get(4)?,
            })
        })?;
        rows.collect()
    }

    // how many messages are waiting to be read
    pub fn unread_messages(&self, user_id: i64) -> SqlResult<i64> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT COUNT(*) FROM messages WHERE recipient_id = ?1 AND read = 0",
            [user_id],
            |row| row.get(0),
        )
    }

    // file a report. Err(id of the open one) if they already reported this person for the same thing
    pub fn create_report(&self, reporter_id: i64, reported_id: i64, category: &str, details: &str) -> SqlResult<Result<i64, i64>> {
        let conn = self.conn.lock().unwrap();
        let open: Option<i64> = conn
            .query_row(
                "SELECT id FROM reports WHERE reporter_id = ?1 AND reported_id = ?2 AND category = ?3 AND status = 'open'",
                params![reporter_id, reported_id, category],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(id) = open {
            return Ok(Err(id));
        }
        conn.execute(
            "INSERT INTO reports (reporter_id, reported_id, category, details) VALUES (?1, ?2, ?3, ?4)",
            params![reporter_id, reported_id, category, details],
        )?;
        Ok(Ok(conn.last_insert_rowid()))
    }

    // reports someone has filed, newest first
    pub fn reports_by(&self, reporter_id: i64) -> SqlResult<Vec<Report>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT r.id, r.reporter_id, u.username, r.category, r.details, r.status, r.created_at
             FROM reports r JOIN users u ON u.id = r.reported_id WHERE r.reporter_id = ?1 ORDER BY r.id DESC",
        )?;
        let rows = stmt.query_map([reporter_id], |row| {
            let category: String = row.get(3)?;
            Ok(Report {
                id: row.get(0)?,
                reporter_id: row.get(1)?,
                reported: row.get(2)?,
                category_label: category_label(&category),
                category,
                details: row.get(4)?,
                status: row.get(5)?,
                created_at: row.get(6)?,
            })
        })?;
        rows.collect()
    }

    // counts users
    pub fn count_users(&self) -> SqlResult<i64> {
        let conn = self.conn.lock().unwrap();
        conn.query_row("SELECT COUNT(*) FROM users", [], |row| row.get(0))
    }
}

// test stuff
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_create_and_find_user() {
        let db = Db::open(":memory:").unwrap();
        db.create_user("ada", "hash123").unwrap();
        let user = db.find_user_by_username("ada").unwrap().unwrap();
        assert_eq!(user.username, "ada");
    }

    #[test]
    fn test_find_matches() {
        let db = Db::open(":memory:").unwrap();
        let a = db.create_user("ada", "hash").unwrap();
        let b = db.create_user("bob", "hash").unwrap();
        db.update_profile(a, "python, math", "guitar").unwrap();
        db.update_profile(b, "guitar", "python").unwrap();
        let ada = db.find_user_by_id(a).unwrap().unwrap();
        let matches = db.find_matches(&ada).unwrap();
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].username, "bob");
    }

    #[test]
    fn test_fuzzy_and_one_way_trades() {
        let db = Db::open(":memory:").unwrap();
        let a = db.create_user("ada", "hash").unwrap();
        let b = db.create_user("bob", "hash").unwrap();
        let c = db.create_user("cy", "hash").unwrap();
        db.update_profile(a, "Calc II", "guitar").unwrap();
        db.update_profile(b, "guitar lessons", "calculus").unwrap();
        db.update_profile(c, "", "calculus").unwrap();
        let ada = db.find_user_by_id(a).unwrap().unwrap();
        let trades = db.find_trades(&ada).unwrap();
        assert_eq!(trades.len(), 2);
        // bob is a two-way swap even though the names differ
        let bob = trades.iter().find(|t| t.user.id == b).unwrap();
        assert_eq!(bob.they_teach, vec!["guitar lessons".to_string()]);
        assert_eq!(bob.you_teach, vec!["Calc II".to_string()]);
        // cy only wants something from ada
        let cy = trades.iter().find(|t| t.user.id == c).unwrap();
        assert!(cy.they_teach.is_empty());
        assert_eq!(db.find_matches(&ada).unwrap().len(), 1);
    }

    #[test]
    fn test_flyers() {
        let db = Db::open(":memory:").unwrap();
        let a = db.create_user("ada", "hash").unwrap();
        let b = db.create_user("bob", "hash").unwrap();
        db.update_profile(b, "", "python").unwrap();
        let id = db.create_flyer(a, "offer", "Intro Python", "", "gold").unwrap();

        // drafts stay off the board
        assert!(db.published_flyers().unwrap().is_empty());
        // only the owner can publish, and the first publish is flagged
        assert_eq!(db.publish_flyer(id, b).unwrap(), None);
        assert_eq!(db.publish_flyer(id, a).unwrap(), Some(true));
        assert_eq!(db.published_flyers().unwrap().len(), 1);

        // a published offer flyer counts as something ada teaches
        let bob = db.find_user_by_id(b).unwrap().unwrap();
        let trades = db.find_trades(&bob).unwrap();
        assert_eq!(trades[0].flyers.len(), 1);

        // taking it down and putting it back up isn't a first publish
        assert!(db.unpublish_flyer(id, a).unwrap());
        assert_eq!(db.publish_flyer(id, a).unwrap(), Some(false));

        // views count once per person
        assert!(db.record_view(id, b).unwrap());
        assert!(!db.record_view(id, b).unwrap());
        assert_eq!(db.flyer_by_id(id).unwrap().unwrap().views, 1);

        assert!(!db.delete_flyer(id, b).unwrap());
        assert!(db.delete_flyer(id, a).unwrap());
        assert!(db.flyer_by_id(id).unwrap().is_none());
    }

    #[test]
    fn test_swaps() {
        let db = Db::open(":memory:").unwrap();
        let a = db.create_user("ada", "hash").unwrap();
        let b = db.create_user("bob", "hash").unwrap();
        let c = db.create_user("cy", "hash").unwrap();
        let id = db.create_flyer(b, "offer", "Guitar", "", "mint").unwrap();
        let flyer = db.flyer_by_id(id).unwrap().unwrap();

        // ada asks, and can't ask again while it's open
        let s = db.create_swap(&flyer, a, "Guitar", "Resume feedback", "hi").unwrap().unwrap();
        assert_eq!(db.create_swap(&flyer, a, "Guitar", "Python", "").unwrap(), None);
        assert_eq!(db.pending_count_for_flyer(id).unwrap(), 1);
        let swap = db.swap_by_id(s).unwrap().unwrap();
        assert_eq!((swap.requester.as_str(), swap.owner.as_str(), swap.status.as_str()), ("ada", "bob", "pending"));

        // only bob can answer it, and cy can't touch it
        assert!(!db.answer_swap(s, a, true, "").unwrap());
        assert!(!db.answer_swap(s, c, true, "").unwrap());
        assert!(!db.cancel_swap(s, c).unwrap());
        assert!(db.answer_swap(s, b, true, "").unwrap());
        // an answered request can't be answered again
        assert!(!db.answer_swap(s, b, false, "").unwrap());
        assert_eq!(db.swap_by_id(s).unwrap().unwrap().status, "accepted");
        // still open while accepted
        assert!(db.open_swap_for(id, a).unwrap().is_some());

        // cy asks, cancels, and can ask again after
        let s2 = db.create_swap(&flyer, c, "Guitar", "Spanish", "").unwrap().unwrap();
        assert!(db.cancel_swap(s2, c).unwrap());
        assert!(db.open_swap_for(id, c).unwrap().is_none());
        let s3 = db.create_swap(&flyer, c, "Guitar", "Spanish", "").unwrap().unwrap();
        assert!(db.answer_swap(s3, b, false, "Full this month").unwrap());
        assert_eq!(db.swap_by_id(s3).unwrap().unwrap().reply, "Full this month");

        assert_eq!(db.swaps_for(b).unwrap().len(), 3);
        assert_eq!(db.swaps_for(a).unwrap().len(), 1);
    }

    #[test]
    fn test_schedule_complete_review() {
        let db = Db::open(":memory:").unwrap();
        let a = db.create_user("alice", "hash").unwrap();
        let b = db.create_user("bob", "hash").unwrap();
        let c = db.create_user("cara", "hash").unwrap();
        let id = db.create_flyer(b, "offer", "Guitar", "", "mint").unwrap();
        let flyer = db.flyer_by_id(id).unwrap().unwrap();
        let s = db.create_swap(&flyer, a, "Guitar", "Python", "").unwrap().unwrap();

        // the owner can't cancel a pending request (they decline it), and it can't be scheduled yet
        assert!(!db.cancel_swap(s, b).unwrap());
        assert!(!db.set_swap_time(s, a, "2030-05-12 14:00", "Google Meet").unwrap());
        db.answer_swap(s, b, true, "").unwrap();

        // dates: past, future, and not real
        assert_eq!(db.is_future("2020-01-01 14:00", 0).unwrap(), Some(false));
        assert_eq!(db.is_future("2030-05-12 14:00", 0).unwrap(), Some(true));
        assert_eq!(db.is_future("2030-02-31 14:00", 0).unwrap(), None);
        assert_eq!(db.is_future("tomorrow", 0).unwrap(), None);

        // alice suggests a time. cara can't touch it, alice can't confirm her own, bob can
        assert!(db.set_swap_time(s, a, "2030-05-12 14:00", "Google Meet").unwrap());
        assert!(!db.set_swap_time(s, c, "2030-05-14 14:00", "Library").unwrap());
        assert!(!db.confirm_swap_time(s, a).unwrap());
        assert!(!db.complete_swap(s, a).unwrap());
        assert!(db.confirm_swap_time(s, b).unwrap());
        let swap = db.swap_by_id(s).unwrap().unwrap();
        assert_eq!((swap.status.as_str(), swap.meet_label.as_str()), ("scheduled", "May 12, 2030 at 2:00 PM"));

        // changing the time needs confirming again
        assert!(db.set_swap_time(s, b, "2030-05-13 15:00", "Google Meet").unwrap());
        assert_eq!(db.swap_by_id(s).unwrap().unwrap().status, "accepted");
        assert!(db.confirm_swap_time(s, a).unwrap());

        // cara can't complete it, alice can, and only once
        assert!(!db.complete_swap(s, c).unwrap());
        assert!(db.complete_swap(s, a).unwrap());
        assert!(!db.complete_swap(s, b).unwrap());
        assert!(!db.cancel_swap(s, a).unwrap());
        assert_eq!(db.completed_count(b).unwrap(), 1);

        // one review each. alice reviews bob for guitar
        let swap = db.swap_by_id(s).unwrap().unwrap();
        assert!(db.add_review(&swap, a, 5, "Helpful teacher").unwrap());
        assert!(!db.add_review(&swap, a, 4, "again").unwrap());
        assert!(db.add_review(&swap, b, 4, "").unwrap());
        let reviews = db.reviews_for(b).unwrap();
        assert_eq!(reviews.len(), 1);
        assert_eq!((reviews[0].stars, reviews[0].skill.as_str(), reviews[0].reviewer.as_str()), (5, "Guitar", "alice"));
        assert_eq!(db.reviews_for(a).unwrap()[0].skill, "Python");
        assert!(db.reviewed_swaps(a).unwrap().contains(&s));
        // 0 or 6 stars never get stored
        let s3 = db.create_swap(&flyer, c, "Guitar", "Rust", "").unwrap().unwrap();
        let swap3 = db.swap_by_id(s3).unwrap().unwrap();
        assert!(!db.add_review(&swap3, c, 0, "").unwrap());
        assert!(!db.add_review(&swap3, c, 6, "").unwrap());
        assert!(db.reviews_for(b).unwrap().len() == 1);
        db.cancel_swap(s3, c).unwrap();

        // a scheduled swap can be called off by either person
        let s2 = db.create_swap(&flyer, c, "Guitar", "Rust", "").unwrap().unwrap();
        db.answer_swap(s2, b, true, "").unwrap();
        assert!(db.cancel_swap(s2, b).unwrap());
        assert_eq!(db.swap_by_id(s2).unwrap().unwrap().status, "cancelled");
    }

    #[test]
    fn test_messages_reports_edits() {
        let db = Db::open(":memory:").unwrap();
        let a = db.create_user("alice", "hash").unwrap();
        let b = db.create_user("bob", "hash").unwrap();
        let c = db.create_user("cara", "hash").unwrap();

        // messages: bob sees exactly what alice sent, unread until he opens it
        db.send_message(a, b, "Meet link for 2 PM: https://meet.google.com/abc").unwrap();
        db.send_message(b, a, "Got it").unwrap();
        db.send_message(c, b, "Hi bob").unwrap();
        assert_eq!(db.unread_messages(b).unwrap(), 2);
        let thread = db.conversation(b, a).unwrap();
        assert_eq!(thread.len(), 2);
        assert_eq!(thread[0].body, "Meet link for 2 PM: https://meet.google.com/abc");
        assert!(!thread[0].mine && thread[1].mine);
        db.mark_messages_read(b, a).unwrap();
        assert_eq!(db.unread_messages(b).unwrap(), 1);
        // cara isn't part of alice and bob's conversation
        assert!(db.conversation(c, a).unwrap().is_empty());
        let inbox = db.conversations_for(b).unwrap();
        assert_eq!(inbox.len(), 2);
        assert_eq!((inbox[0].username.as_str(), inbox[0].unread), ("cara", 1));
        assert_eq!((inbox[1].username.as_str(), inbox[1].last_mine), ("alice", true));

        // reports: the same open report can't be filed twice, a different reason can
        let r = db.create_report(a, b, "harassment", "Sent rude messages").unwrap().unwrap();
        assert_eq!(db.create_report(a, b, "harassment", "Sent rude messages").unwrap(), Err(r));
        assert!(db.create_report(a, b, "no-show", "Didn't come").unwrap().is_ok());
        let mine = db.reports_by(a).unwrap();
        assert_eq!(mine.len(), 2);
        assert_eq!((mine[1].status.as_str(), mine[1].category_label.as_str()), ("open", "Harassment"));
        assert!(db.reports_by(b).unwrap().is_empty());

        // edits: only the owner can change a flyer
        let id = db.create_flyer(a, "offer", "Pyhton", "", "mint").unwrap();
        assert!(!db.update_flyer(id, b, "offer", "Hacked", "", "mint").unwrap());
        assert!(db.update_flyer(id, a, "offer", "Python", "Beginner tutor", "gold").unwrap());
        let f = db.flyer_by_id(id).unwrap().unwrap();
        assert_eq!((f.title.as_str(), f.details.as_str(), f.color.as_str()), ("Python", "Beginner tutor", "gold"));
    }

    #[test]
    fn test_notifications() {
        let db = Db::open(":memory:").unwrap();
        let a = db.create_user("ada", "hash").unwrap();
        db.add_notification(a, "hello", "/board").unwrap();
        assert_eq!(db.unread_count(a).unwrap(), 1);
        db.mark_all_read(a).unwrap();
        assert_eq!(db.unread_count(a).unwrap(), 0);
        assert!(db.notifications_for(a).unwrap()[0].read);
    }
}
