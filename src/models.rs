use serde::Serialize;

// a person on the site
#[derive(Debug, Clone, Serialize)]
pub struct User {
    pub id: i64,
    pub username: String,
    // never sent to templates
    #[serde(skip_serializing)]
    pub password_hash: String,
    pub teach: Vec<String>,
    pub want: Vec<String>,
}

// the kinds of flyer and the paper colors you can pick
pub const FLYER_KINDS: [&str; 2] = ["offer", "request"];
pub const FLYER_COLORS: [&str; 4] = ["mint", "gold", "pink", "white"];

// a flyer someone pinned to the board
#[derive(Debug, Clone, Serialize, Default)]
pub struct Flyer {
    pub id: i64,
    pub user_id: i64,
    pub username: String,
    pub kind: String, // "offer" (can teach) or "request" (wants to learn)
    pub title: String,
    pub details: String,
    pub color: String,
    pub published: bool,
    pub views: i64,
    pub created_at: String,
    // text on the tear-off tabs
    pub tab_label: String,
    // filled in per viewer, e.g. "Teaches something you want"
    pub match_note: String,
}

// an alert for a user
#[derive(Debug, Clone, Serialize)]
pub struct Notification {
    pub id: i64,
    pub message: String,
    pub link: String,
    pub read: bool,
    pub created_at: String,
}

// a swap request, sent from someone else's flyer.
// status is "pending", then "accepted" or "declined" by the owner, or "cancelled" by the requester
#[derive(Debug, Clone, Serialize, Default)]
pub struct Swap {
    pub id: i64,
    pub flyer_id: i64,
    // kept even if the flyer is deleted later
    pub flyer_title: String,
    // the person who asked
    pub requester_id: i64,
    pub requester: String,
    // the person whose flyer it was
    pub owner_id: i64,
    pub owner: String,
    // what the requester would learn from the owner
    pub learn: String,
    // what the requester would teach the owner in return
    pub teach: String,
    pub note: String,
    pub status: String,
    // optional reason the owner gave when declining
    pub reply: String,
    pub created_at: String,
    // when and where they meet, "YYYY-MM-DD HH:MM", empty until someone suggests a time
    pub meet_at: String,
    pub place: String,
    // who suggested the time, and whether the other person confirmed it
    pub time_by: i64,
    pub time_ok: bool,
    pub completed_at: String,
    // meet_at written out for people, e.g. "May 12, 2030 at 2:00 PM"
    pub meet_label: String,
    // filled in per viewer: have they reviewed this swap yet
    pub reviewed: bool,
}

// a review left after a completed swap
#[derive(Debug, Clone, Serialize, Default)]
pub struct Review {
    pub id: i64,
    pub swap_id: i64,
    pub reviewer: String,
    pub reviewee: String,
    pub stars: i64,
    pub comment: String,
    // the skill the person being reviewed taught
    pub skill: String,
    pub created_at: String,
}

// "2030-05-12 14:00" -> "May 12, 2030 at 2:00 PM". Anything else comes back unchanged
pub fn nice_time(when: &str) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let parts: Option<(i64, usize, i64, i64, i64)> = (|| {
        let (date, time) = when.split_once(' ')?;
        let mut d = date.split('-');
        let (y, m, day) = (d.next()?.parse().ok()?, d.next()?.parse::<usize>().ok()?, d.next()?.parse().ok()?);
        let (h, min) = time.split_once(':')?;
        Some((y, m, day, h.parse().ok()?, min.get(..2)?.parse().ok()?))
    })();
    match parts {
        Some((y, m, d, h, min)) if (1..=12).contains(&m) && h < 24 => {
            let (h12, half) = match h {
                0 => (12, "AM"),
                1..=11 => (h, "AM"),
                12 => (12, "PM"),
                _ => (h - 12, "PM"),
            };
            format!("{} {d}, {y} at {h12}:{min:02} {half}", MONTHS[m - 1])
        }
        _ => when.to_string(),
    }
}

// one message between two people
#[derive(Debug, Clone, Serialize, Default)]
pub struct Message {
    pub id: i64,
    pub sender_id: i64,
    pub sender: String,
    pub body: String,
    pub created_at: String,
    // filled in per viewer: did they send it
    pub mine: bool,
}

// a row in your inbox: who, their latest message, and how many you haven't read
#[derive(Debug, Clone, Serialize, Default)]
pub struct Conversation {
    pub username: String,
    pub last: String,
    pub last_at: String,
    pub last_mine: bool,
    pub unread: i64,
}

// what you can report someone for: (value saved, label shown)
pub const REPORT_CATEGORIES: [(&str, &str); 6] = [
    ("harassment", "Harassment"),
    ("spam", "Spam or scams"),
    ("no-show", "Didn't show up"),
    ("inappropriate", "Inappropriate content"),
    ("unsafe", "Made me feel unsafe"),
    ("other", "Something else"),
];

// a report about another member
#[derive(Debug, Clone, Serialize, Default)]
pub struct Report {
    pub id: i64,
    pub reporter_id: i64,
    pub reported: String,
    pub category: String,
    pub category_label: String,
    pub details: String,
    // "open" until someone on the team looks at it
    pub status: String,
    pub created_at: String,
}

// the label for a report category, or the raw value if it's unknown
pub fn category_label(category: &str) -> String {
    REPORT_CATEGORIES
        .iter()
        .find(|(value, _)| *value == category)
        .map(|(_, label)| label.to_string())
        .unwrap_or_else(|| category.to_string())
}

// someone you could trade with, and what lines up
#[derive(Debug, Clone, Serialize)]
pub struct Trade {
    pub user: User,
    // their skills that match something you want
    pub they_teach: Vec<String>,
    // your skills that match something they want
    pub you_teach: Vec<String>,
    // their published flyers behind the match
    pub flyers: Vec<Flyer>,
}

// split a comma separated skills string into a list of cleaned up skills
// clean up the skills list
pub fn parse_skills(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

// join skills back into a string
pub fn skills_to_string(skills: &[String]) -> String {
    skills.join(", ")
}

// shorten text and add "…" if it's too long
pub fn shorten(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let cut: String = text.chars().take(max - 1).collect();
    format!("{}…", cut.trim_end())
}

// words that don't say which skill it is ("intro", "lessons", "II", ...)
const FILLER: &[&str] = &[
    "a", "an", "and", "the", "of", "for", "to", "in", "with", "on", "my", "your",
    "intro", "introduction", "basic", "basics", "beginner", "beginners", "intermediate", "advanced",
    "help", "lesson", "lessons", "tutoring", "tutor", "class", "course", "practice", "conversation",
    "skills", "skill", "learn", "learning", "teach", "teaching", "how",
    "i", "ii", "iii", "iv", "v", "101",
];

// short names people use for the same skill
const ALIASES: &[(&str, &str)] = &[
    ("calc", "calculus"),
    ("maths", "math"),
    ("mathematics", "math"),
    ("stats", "statistics"),
    ("js", "javascript"),
    ("ts", "typescript"),
    ("py", "python"),
    ("chem", "chemistry"),
    ("bio", "biology"),
    ("econ", "economics"),
    ("photo", "photography"),
    ("pic", "photography"),
];

// boil a skill down to the words that matter: "Intro to Calc II" -> ["calculus"]
pub fn skill_keywords(skill: &str) -> Vec<String> {
    let lower = skill.to_lowercase().replace("c++", "cpp").replace("c#", "csharp");
    let mut words = Vec::new();
    for word in lower.split(|c: char| !c.is_alphanumeric()) {
        if word.is_empty() || FILLER.contains(&word) || word.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let word = ALIASES.iter().find(|(short, _)| *short == word).map_or(word, |(_, full)| *full);
        // treat plurals the same: "guitars" -> "guitar"
        let word = if word.len() > 4 && word.ends_with('s') && !word.ends_with("ss") {
            &word[..word.len() - 1]
        } else {
            word
        };
        if !words.iter().any(|w| w == word) {
            words.push(word.to_string());
        }
    }
    words
}

// do two skills mean the same thing? "Calculus" and "Calc II" do, "Java" and "JavaScript" don't
pub fn skills_match(a: &str, b: &str) -> bool {
    let ka = skill_keywords(a);
    let kb = skill_keywords(b);
    if ka.is_empty() || kb.is_empty() {
        // nothing left after dropping filler, so compare the whole thing
        return a.trim().eq_ignore_ascii_case(b.trim());
    }
    ka.iter().any(|w| kb.contains(w))
}

// the skills in `mine` that match anything in `theirs`
pub fn matching_skills(mine: &[String], theirs: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for skill in mine {
        if theirs.iter().any(|t| skills_match(skill, t)) && !out.iter().any(|o| o.eq_ignore_ascii_case(skill)) {
            out.push(skill.clone());
        }
    }
    out
}

// test stuff
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_skills_match() {
        assert!(skills_match("Calculus", "Calc II"));
        assert!(skills_match("intro Python", "python"));
        assert!(skills_match("Guitar lessons", "guitars"));
        assert!(skills_match("Statistics", "stats help"));
        assert!(!skills_match("Spanish conversation", "English conversation"));
        assert!(!skills_match("Java", "JavaScript"));
        assert!(!skills_match("C++", "C#"));
        assert!(skills_match("Help", "help"));
    }

    #[test]
    fn test_matching_skills() {
        let mine = vec!["Calc II".to_string(), "Film photography".to_string(), "calc 2".to_string()];
        let theirs = vec!["calculus".to_string()];
        assert_eq!(matching_skills(&mine, &theirs), vec!["Calc II".to_string(), "calc 2".to_string()]);
    }

    #[test]
    fn test_shorten() {
        assert_eq!(shorten("Guitar", 10), "Guitar");
        assert_eq!(shorten("Calculus II help", 10), "Calculus…");
    }

    #[test]
    fn test_nice_time() {
        assert_eq!(nice_time("2030-05-12 14:00"), "May 12, 2030 at 2:00 PM");
        assert_eq!(nice_time("2030-01-03 00:05"), "Jan 3, 2030 at 12:05 AM");
        assert_eq!(nice_time("2030-12-31 12:30"), "Dec 31, 2030 at 12:30 PM");
        assert_eq!(nice_time(""), "");
    }
}
