//! Fuzzy search over recipes, ranked best first: the SSH Launch panel's
//! search. The site and the web app's Launch panel rank the same way
//! (frontend/src/components/launch/fuzzy.ts); keep the two in step.
//!
//! Each word typed scores against the recipe's fields, the best field
//! counting: a whole word 100, a word's start 80, anywhere in the field 60;
//! in the name or id only, the letters in order with gaps 40 down to 20;
//! in the name, id or tags only, a word of 4 letters or more one typo away
//! (two from 8 letters) 30. Fields weigh: name 4, id 3, tags and category
//! 2, tools 2, summary 1. A recipe matches when every word scores; one
//! whose name matches more of the words ranks first, whatever the scores.
//! Case is ignored; the catalog is ASCII, so no accents are folded here.

use crate::{Category, Recipe};

impl Category {
    /// The category in words, as the Launch panels' chips say it.
    pub fn words(self) -> &'static str {
        match self {
            Self::Agents => "Agents",
            Self::ChatBots => "Chat bots",
            Self::Coding => "Coding",
            Self::Automation => "Automation",
            Self::SelfHosted => "Self-hosted",
            Self::Games => "Games",
            Self::Media => "Media",
            Self::Network => "Network",
            Self::Ai => "AI",
            Self::Creative => "Creative",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    Name,
    Id,
    Tags,
    Tools,
    Summary,
}

impl Field {
    fn weight(self) -> u32 {
        match self {
            Self::Name => 4,
            Self::Id => 3,
            Self::Tags | Self::Tools => 2,
            Self::Summary => 1,
        }
    }
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty())
}

/// Optimal string alignment distance (Damerau-Levenshtein without
/// substring moves), over chars.
fn distance(a: &[char], b: &[char]) -> usize {
    let width = b.len() + 1;
    let mut table = vec![0usize; (a.len() + 1) * width];
    for i in 0..=a.len() {
        table[i * width] = i;
    }
    for (j, cell) in table.iter_mut().enumerate().take(width) {
        *cell = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut best = (table[(i - 1) * width + j] + 1).min(table[i * width + j - 1] + 1).min(table[(i - 1) * width + j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(table[(i - 2) * width + j - 2] + 1);
            }
            table[i * width + j] = best;
        }
    }
    table[a.len() * width + b.len()]
}

/// The letters of `token` in order in `text` (spaces left out): 40 less
/// the letters skipped between the first and the last, at least 20. The
/// earliest start that matches, each letter taken as soon as it comes.
fn subsequence(token: &[char], text: &str) -> Option<u32> {
    let text: Vec<char> = text.chars().filter(|c| !c.is_whitespace()).collect();
    let first = *token.first()?;
    for start in (0..text.len()).filter(|&at| text[at] == first) {
        let mut at = start;
        let mut found = true;
        for letter in &token[1..] {
            match text[at + 1..].iter().position(|c| c == letter) {
                Some(step) => at += 1 + step,
                None => {
                    found = false;
                    break;
                }
            }
        }
        if !found {
            // A later start finds no more of the letters than this one did.
            return None;
        }
        let gaps = (at - start + 1).saturating_sub(token.len());
        return Some(40 - gaps.min(20) as u32);
    }
    None
}

/// How well one typed word matches one field, before the field's weight.
fn token_score(token: &str, letters: &[char], text: &str, field: Field) -> u32 {
    if words(text).any(|word| word == token) {
        return 100;
    }
    if words(text).any(|word| word.starts_with(token)) {
        return 80;
    }
    if text.contains(token) {
        return 60;
    }
    if matches!(field, Field::Name | Field::Id) && letters.len() >= 2 {
        if let Some(score) = subsequence(letters, text) {
            return score;
        }
    }
    if matches!(field, Field::Name | Field::Id | Field::Tags) && letters.len() >= 4 {
        let limit = if letters.len() >= 8 { 2 } else { 1 };
        let close = words(text).any(|word| {
            let word: Vec<char> = word.chars().collect();
            distance(letters, &word) <= limit || (word.len() > letters.len() && distance(letters, &word[..letters.len()]) <= limit)
        });
        if close {
            return 30;
        }
    }
    0
}

/// The recipe's score for `query`, or `None` when some word typed matches
/// nothing. An empty query scores 0 for every recipe.
pub fn score(recipe: &Recipe, query: &str) -> Option<u32> {
    scored(recipe, query).map(|(score, _)| score)
}

/// The score summed over the words typed, and how many of them match in
/// the name; `None` when a word matches nowhere.
fn scored(recipe: &Recipe, query: &str) -> Option<(u32, usize)> {
    let fields = [
        (Field::Name, recipe.name.to_lowercase()),
        (Field::Id, recipe.id.replace(['-', '/'], " ").to_lowercase()),
        (Field::Tags, format!("{} {}", recipe.tags.join(" "), recipe.category.words()).to_lowercase()),
        (Field::Tools, recipe.tools.join(" ").to_lowercase()),
        (Field::Summary, recipe.summary.to_lowercase()),
    ];
    let (mut total, mut named) = (0, 0);
    for token in query.split_whitespace().map(str::to_lowercase) {
        let letters: Vec<char> = token.chars().collect();
        let each: Vec<u32> = fields.iter().map(|(field, text)| token_score(&token, &letters, text, *field) * field.weight()).collect();
        let best = each.iter().copied().max().unwrap_or(0);
        if best == 0 {
            return None;
        }
        total += best;
        named += usize::from(each[0] > 0);
    }
    Some((total, named))
}

/// The recipes that match `query`: those whose name matches more of the
/// words first, whatever the scores ("minecraft" lists every Minecraft
/// recipe before Blockbench, which has the word only as a tag; owner,
/// 2026-12-08), then best score first, ties in the order given; all of
/// them, in that order, for an empty query. The web ranks the same way.
pub fn rank<'a>(recipes: impl IntoIterator<Item = &'a Recipe>, query: &str) -> Vec<&'a Recipe> {
    let mut ranked: Vec<(usize, u32, usize, &Recipe)> =
        recipes.into_iter().enumerate().filter_map(|(at, recipe)| scored(recipe, query).map(|(score, named)| (named, score, at, recipe))).collect();
    ranked.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)).then(a.2.cmp(&b.2)));
    ranked.into_iter().map(|(_, _, _, recipe)| recipe).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recipe(id: &str, name: &str, summary: &str, category: Category, tags: &[&str], tools: &[&str]) -> Recipe {
        let text = format!(
            "zydra-recipe: 2\nid: {id}\nname: {name}\nsummary: {summary}\ncategory: {}\ntags: [{}]\nneeds:\n  plan: any\ntools: [{}]\nopen:\n  - terminal: echo hi\n",
            category.as_str(),
            tags.join(", "),
            tools.join(", ")
        );
        Recipe::from_yaml(&text).unwrap_or_else(|error| panic!("{id}: {error}"))
    }

    fn catalog() -> Vec<Recipe> {
        vec![
            recipe("actual-budget", "Actual Budget", "Fast, private envelope budgeting in your browser.", Category::SelfHosted, &["finance"], &[]),
            recipe("blender", "Blender", "Model, animate and render in 3D on your desktop's GPU.", Category::Creative, &["3d"], &[]),
            recipe("blockbench", "Blockbench", "Make low-poly 3D models and textures, for Minecraft mods or any game.", Category::Creative, &["3d"], &[]),
            recipe("claude-code", "Claude Code", "Anthropic's coding agent, in a terminal in your desktop.", Category::Agents, &["agent"], &["claude"]),
            recipe("codex", "Codex", "OpenAI's coding agent in a terminal.", Category::Agents, &["agent"], &["codex"]),
            recipe("minecraft-bedrock", "Minecraft server (Bedrock)", "A Bedrock server for phones and consoles.", Category::Games, &["minecraft"], &[]),
            recipe("minecraft-paper", "Minecraft server (Paper)", "Your own Minecraft Java server with plugins.", Category::Games, &["minecraft"], &[]),
            recipe("uptime-kuma", "Uptime Kuma", "Watch your sites and get told when one is down.", Category::SelfHosted, &["monitoring"], &[]),
        ]
    }

    fn ids(found: &[&Recipe]) -> Vec<String> {
        found.iter().map(|recipe| recipe.id.clone()).collect()
    }

    #[test]
    fn a_whole_name_ranks_its_recipes_first() {
        let all = catalog();
        let found = ids(&rank(&all, "minecraft"));
        assert_eq!(&found[..2], ["minecraft-bedrock", "minecraft-paper"], "{found:?}");
        // Blockbench says Minecraft only in its summary: after both servers.
        assert!(found.iter().position(|id| id == "blockbench") > Some(1), "{found:?}");
    }

    /// WelcomeShots: Blockbench ranked second for "minecraft" on the web,
    /// where its tags say Minecraft. A name match ranks first even where a
    /// tag match scores more.
    #[test]
    fn a_name_match_ranks_above_a_tag_match_that_scores_more() {
        let all = vec![
            recipe("blockbench", "Blockbench", "A 3D model editor.", Category::Creative, &["minecraft", "models"], &[]),
            // Its name has the letters in order with gaps only.
            recipe("craft-lab", "Mine Craft Lab", "Mods.", Category::Games, &[], &[]),
        ];
        assert!(score(&all[0], "minecraft") > score(&all[1], "minecraft"), "the tag's whole word outscores the name's spread letters");
        assert_eq!(ids(&rank(&all, "minecraft")), ["craft-lab", "blockbench"]);
    }

    #[test]
    fn a_typo_still_finds_it() {
        let all = catalog();
        for typed in ["mincraft", "minecrat", "blendr", "claud"] {
            let found = ids(&rank(&all, typed));
            let wanted = if typed.starts_with('m') { "minecraft" } else if typed.starts_with('b') { "blender" } else { "claude-code" };
            assert!(found.first().is_some_and(|id| id.starts_with(wanted)), "{typed}: {found:?}");
        }
    }

    #[test]
    fn letters_in_order_find_a_name() {
        let all = catalog();
        assert_eq!(ids(&rank(&all, "upkuma")).first().map(String::as_str), Some("uptime-kuma"));
        assert_eq!(ids(&rank(&all, "clcode")).first().map(String::as_str), Some("claude-code"));
    }

    #[test]
    fn every_word_must_match_and_the_best_comes_first() {
        let all = catalog();
        let found = ids(&rank(&all, "claude code"));
        assert_eq!(found.first().map(String::as_str), Some("claude-code"), "{found:?}");
        assert!(rank(&all, "xqzv").is_empty());
        assert!(rank(&all, "claude xqzv").is_empty());
    }

    #[test]
    fn an_empty_query_keeps_the_catalog_order() {
        let all = catalog();
        assert_eq!(ids(&rank(&all, "  ")), ids(&all.iter().collect::<Vec<_>>()));
    }

    #[test]
    fn category_words_count() {
        let all = catalog();
        let found = ids(&rank(&all, "self-hosted"));
        assert!(found.contains(&"uptime-kuma".to_owned()) && found.contains(&"actual-budget".to_owned()), "{found:?}");
    }

    #[test]
    fn distance_counts_a_swap_as_one() {
        let chars = |text: &str| text.chars().collect::<Vec<_>>();
        assert_eq!(distance(&chars("mincraft"), &chars("minecraft")), 1);
        assert_eq!(distance(&chars("bledner"), &chars("blender")), 1);
        assert_eq!(distance(&chars("abc"), &chars("abc")), 0);
    }
}
