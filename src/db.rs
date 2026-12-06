use crate::models::{matching_skills, parse_skills, shorten, skills_match, Flyer, Notification, Trade, User};
use rusqlite::{params, Connection, OptionalExtension, Result as SqlResult};
use std::collections::HashMap;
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
";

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
