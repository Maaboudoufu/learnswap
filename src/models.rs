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
}
