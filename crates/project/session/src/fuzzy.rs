// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Shared high-precision fuzzy finder (fzf / VS Code / Zed style).
//!
//! Features:
//! - Unicode case & diacritic folding while preserving exact original character highlight indices
//! - Word-boundary / CamelCase / acronym bonus + consecutive-run bonus
//! - Multi-term matching across title and subtitle/tags
//! - Domain alias & synonym expansion (e.g. `plg mgr`, `aud buf`, `exp wav`, `inst vst`)
//! - Bounded 1-edit Damerau-Levenshtein typo tolerance on tokens >= 4 chars
//! - Moderate recency/frequency boost (`UsageHistory`) and deterministic ordering

use std::collections::BTreeMap;

/// Match result with relevance score and sorted original Unicode character highlight indices.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Match {
    pub score: i32,
    pub title_indices: Vec<usize>,
    pub subtitle_indices: Vec<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Boundary {
    Start,
    Word,
    Inner,
}

/// Pre-normalized text buffer retaining original Unicode character positions for highlighting.
#[derive(Debug, Clone)]
pub struct PreparedText {
    folded: Vec<char>,
    orig_idx: Vec<usize>,
    upper_orig: Vec<bool>,
    boundary: Vec<Boundary>,
    words: Vec<WordSpan>,
}

#[derive(Debug, Clone)]
struct WordSpan {
    start: usize,
    end: usize,
}

impl PreparedText {
    /// Pre-computes folded characters, boundaries, and word spans once for repeated queries.
    pub fn new(raw: &str) -> Self {
        let mut folded = Vec::with_capacity(raw.len());
        let mut orig_idx = Vec::with_capacity(raw.len());
        let mut upper_orig = Vec::with_capacity(raw.len());
        let mut boundary = Vec::with_capacity(raw.len());

        let mut prev_sep = true;
        let mut prev_lower = false;
        let mut prev_digit = false;

        for (oi, ch) in raw.chars().enumerate() {
            let is_upper = ch.is_uppercase();
            let is_digit = ch.is_ascii_digit();
            let is_alnum = ch.is_alphanumeric();
            let f = fold_char(ch);
            let pos = folded.len();
            let b = if pos == 0 || prev_sep {
                Boundary::Start
            } else if (prev_lower && is_upper) || (prev_digit != is_digit && is_alnum) {
                Boundary::Word
            } else {
                Boundary::Inner
            };
            folded.push(f);
            orig_idx.push(oi);
            upper_orig.push(is_upper);
            boundary.push(b);

            prev_sep = !is_alnum;
            prev_lower = ch.is_lowercase();
            prev_digit = is_digit && is_alnum;
        }

        let mut words = Vec::new();
        let mut i = 0;
        while i < folded.len() {
            if folded[i].is_alphanumeric() {
                let start = i;
                while i < folded.len() && folded[i].is_alphanumeric() {
                    i += 1;
                }
                words.push(WordSpan { start, end: i });
            } else {
                i += 1;
            }
        }

        Self {
            folded,
            orig_idx,
            upper_orig,
            boundary,
            words,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.folded.is_empty()
    }
}

#[derive(Debug, Clone)]
struct QueryToken {
    folded: Vec<char>,
    raw_upper: Vec<bool>,
    aliases: &'static [&'static str],
}

/// Parsed & folded multi-term fuzzy query.
#[derive(Debug, Clone)]
pub struct PreparedQuery {
    trimmed_folded: Vec<char>,
    full_folded: Vec<char>,
    tokens: Vec<QueryToken>,
}

impl PreparedQuery {
    /// Parses `query` into folded multi-term tokens with domain aliases.
    pub fn new(query: &str) -> Self {
        let trimmed = query.trim();
        let trimmed_folded: Vec<char> = trimmed.chars().map(fold_char).collect();
        let mut full_folded = Vec::with_capacity(trimmed.len());
        for &ch in &trimmed_folded {
            if !ch.is_whitespace() {
                full_folded.push(ch);
            }
        }
        let tokens = trimmed
            .split_whitespace()
            .filter_map(|tok| {
                let folded: Vec<char> = tok.chars().map(fold_char).collect();
                if folded.is_empty() {
                    return None;
                }
                let raw_upper: Vec<bool> = tok.chars().map(char::is_uppercase).collect();
                let key: String = folded.iter().collect();
                let aliases = alias_targets(&key);
                Some(QueryToken {
                    folded,
                    raw_upper,
                    aliases,
                })
            })
            .collect();
        Self {
            trimmed_folded,
            full_folded,
            tokens,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.tokens.is_empty()
    }
}

/// Bounded MRU + frequency history for moderate score boosts across queries.
#[derive(Debug, Clone)]
pub struct UsageHistory {
    counts: BTreeMap<String, u32>,
    recent: Vec<String>,
    max_recent: usize,
}

impl Default for UsageHistory {
    fn default() -> Self {
        Self::new(48)
    }
}

impl UsageHistory {
    pub fn new(max_recent: usize) -> Self {
        Self {
            counts: BTreeMap::new(),
            recent: Vec::new(),
            max_recent: max_recent.max(1),
        }
    }

    /// Records usage of a canonical action/item identifier.
    pub fn record(&mut self, id: impl Into<String>) {
        let id = id.into();
        let c = self.counts.entry(id.clone()).or_insert(0);
        *c = c.saturating_add(1);
        if let Some(pos) = self.recent.iter().position(|r| r == &id) {
            self.recent.remove(pos);
        }
        self.recent.insert(0, id);
        if self.recent.len() > self.max_recent {
            self.recent.truncate(self.max_recent);
        }
    }

    /// Returns a moderate bonus (0..=140) combining recency and frequency without overpowering relevance.
    pub fn boost(&self, id: &str) -> i32 {
        let recency_bonus = self.recent.iter().position(|r| r == id).map_or(0, |pos| {
            ((self.max_recent - pos) as i32 * 80) / self.max_recent as i32
        });
        let freq = self.counts.get(id).copied().unwrap_or(0);
        let freq_bonus = (freq.min(16) as f32).sqrt() as i32 * 15; // max 60
        recency_bonus + freq_bonus
    }
}

/// Matches a pre-parsed query against raw `title` and `subtitle` strings.
pub fn match_query(query: &PreparedQuery, title: &str, subtitle: &str) -> Option<Match> {
    if query.is_empty() {
        return Some(Match {
            score: 0,
            title_indices: Vec::new(),
            subtitle_indices: Vec::new(),
        });
    }
    let t = PreparedText::new(title);
    let s = if subtitle.is_empty() {
        None
    } else {
        Some(PreparedText::new(subtitle))
    };
    match_prepared(query, &t, s.as_ref())
}

/// Matches a multi-term query where each token must independently match either `title` or one of `fields`
/// (prevents a single token from spuriously spanning across distinct metadata columns like vendor + status).
pub fn match_fields(
    query: &PreparedQuery,
    title: &PreparedText,
    fields: &[&PreparedText],
) -> Option<Match> {
    if query.is_empty() {
        return Some(Match {
            score: 0,
            title_indices: Vec::new(),
            subtitle_indices: Vec::new(),
        });
    }
    let mut token_sum = 0i32;
    let mut title_hits = 0usize;
    let mut title_indices = Vec::new();
    let mut subtitle_indices = Vec::new();

    if query.tokens.len() > 1 {
        if let Some((ps, idx)) = score_raw_chars(&query.trimmed_folded, &[], title)
            && ps >= 1_100
        {
            return Some(Match {
                score: ps + 1_280,
                title_indices: idx,
                subtitle_indices: Vec::new(),
            });
        }
        let joined_tok = QueryToken {
            folded: query.full_folded.clone(),
            raw_upper: Vec::new(),
            aliases: &[],
        };
        if let Some((ps, idx)) = score_token_in_text(&joined_tok, title) {
            return Some(Match {
                score: ps + 1_260,
                title_indices: idx,
                subtitle_indices: Vec::new(),
            });
        }
    }

    for tok in &query.tokens {
        let tm = score_token_in_text(tok, title);
        let mut best_sec: Option<(usize, i32, Vec<usize>)> = None;
        for (fi, f) in fields.iter().enumerate() {
            if let Some((ss, sidx)) = score_token_in_text(tok, f)
                && best_sec.as_ref().is_none_or(|b| ss > b.1)
            {
                best_sec = Some((fi, ss, sidx));
            }
        }
        match (tm, best_sec) {
            (Some((ts, tidx)), Some((_, ss, _))) if ts + 400 >= ss / 2 => {
                token_sum += ts;
                title_hits += 1;
                title_indices.extend(tidx);
            }
            (Some((ts, tidx)), None) => {
                token_sum += ts;
                title_hits += 1;
                title_indices.extend(tidx);
            }
            (_, Some((fi, ss, sidx))) => {
                token_sum += ss / 2;
                if fi == 0 {
                    subtitle_indices.extend(sidx);
                }
            }
            (None, None) => return None,
        }
    }
    let avg = token_sum / query.tokens.len() as i32;
    let tier = if title_hits == query.tokens.len() {
        1_200 + if query.tokens.len() > 1 { 60 } else { 0 }
    } else if title_hits > 0 {
        700
    } else {
        0
    };
    title_indices.sort_unstable();
    title_indices.dedup();
    subtitle_indices.sort_unstable();
    subtitle_indices.dedup();
    Some(Match {
        score: avg + tier,
        title_indices,
        subtitle_indices,
    })
}

/// Convenience one-shot matcher when caching `PreparedQuery`/`PreparedText` is not practical.
pub fn fuzzy_match(query: &str, title: &str, subtitle: &str) -> Option<Match> {
    let q = PreparedQuery::new(query);
    match_query(&q, title, subtitle)
}

/// Matches pre-normalized [`PreparedQuery`] against pre-normalized [`PreparedText`] buffers.
pub fn match_prepared(
    query: &PreparedQuery,
    title: &PreparedText,
    subtitle: Option<&PreparedText>,
) -> Option<Match> {
    if query.is_empty() {
        return Some(Match {
            score: 0,
            title_indices: Vec::new(),
            subtitle_indices: Vec::new(),
        });
    }

    if query.tokens.len() == 1 {
        return match_single_token(&query.tokens[0], title, subtitle);
    }

    // Check whole trimmed phrase first (exact / prefix multi-word query) then compact whole-query phrase.
    if let Some((ps, idx)) = score_raw_chars(&query.trimmed_folded, &[], title)
        && ps >= 1_100
    {
        return Some(Match {
            score: ps + 1_280,
            title_indices: idx,
            subtitle_indices: Vec::new(),
        });
    }
    let mut best_single_phrase = None;
    let joined_tok = QueryToken {
        folded: query.full_folded.clone(),
        raw_upper: Vec::new(),
        aliases: &[],
    };
    if let Some((ps, idx)) = score_token_in_text(&joined_tok, title) {
        best_single_phrase = Some(Match {
            score: ps + 1_240,
            title_indices: idx,
            subtitle_indices: Vec::new(),
        });
    }

    // Multi-term intersection: every query token must match title or subtitle.
    // Title tier gets +1200 once (so multi-word subseq does not unfairly beat a strong single-word title substring).
    let mut token_sum = 0i32;
    let mut title_hits = 0usize;
    let mut title_indices = Vec::new();
    let mut subtitle_indices = Vec::new();

    for tok in &query.tokens {
        let tm = score_token_in_text(tok, title);
        let sm = subtitle.and_then(|sub| score_token_in_text(tok, sub));
        match (tm, sm) {
            (Some((ts, tidx)), Some((ss, sidx))) => {
                if ts + 400 >= ss / 2 {
                    token_sum += ts;
                    title_hits += 1;
                    title_indices.extend(tidx);
                } else {
                    token_sum += ss / 2;
                    subtitle_indices.extend(sidx);
                }
            }
            (Some((ts, tidx)), None) => {
                token_sum += ts;
                title_hits += 1;
                title_indices.extend(tidx);
            }
            (None, Some((ss, sidx))) => {
                token_sum += ss / 2;
                subtitle_indices.extend(sidx);
            }
            (None, None) => {
                return best_single_phrase;
            }
        }
    }

    let mut total_score = token_sum / query.tokens.len() as i32;
    if title_hits == query.tokens.len() {
        total_score += 1_200;
        if title_indices.windows(2).all(|w| w[0] <= w[1]) {
            total_score += 60;
        }
    } else if title_hits > 0 {
        total_score += 700;
    }

    title_indices.sort_unstable();
    title_indices.dedup();
    subtitle_indices.sort_unstable();
    subtitle_indices.dedup();

    let multi = Match {
        score: total_score,
        title_indices,
        subtitle_indices,
    };
    match best_single_phrase {
        Some(p) if p.score > multi.score => Some(p),
        _ => Some(multi),
    }
}

fn match_single_token(
    tok: &QueryToken,
    title: &PreparedText,
    subtitle: Option<&PreparedText>,
) -> Option<Match> {
    let tm = score_token_in_text(tok, title);
    let sm = subtitle.and_then(|sub| score_token_in_text(tok, sub));
    match (tm, sm) {
        (Some((ts, tidx)), Some((ss, sidx))) => {
            if ts + 1_200 >= ss / 2 {
                Some(Match {
                    score: ts + 1_200,
                    title_indices: tidx,
                    subtitle_indices: Vec::new(),
                })
            } else {
                Some(Match {
                    score: ss / 2,
                    title_indices: Vec::new(),
                    subtitle_indices: sidx,
                })
            }
        }
        (Some((ts, tidx)), None) => Some(Match {
            score: ts + 1_200,
            title_indices: tidx,
            subtitle_indices: Vec::new(),
        }),
        (None, Some((ss, sidx))) => Some(Match {
            score: ss / 2,
            title_indices: Vec::new(),
            subtitle_indices: sidx,
        }),
        (None, None) => None,
    }
}

fn score_token_in_text(tok: &QueryToken, hay: &PreparedText) -> Option<(i32, Vec<usize>)> {
    if let Some(res) = score_raw_chars(&tok.folded, &tok.raw_upper, hay) {
        return Some(res);
    }
    // Try domain aliases/synonyms when literal token does not match directly.
    let mut best: Option<(i32, Vec<usize>)> = None;
    for &alias in tok.aliases {
        let af: Vec<char> = alias.chars().map(fold_char).collect();
        let au = vec![false; af.len()];
        if let Some((sc, idx)) = score_raw_chars(&af, &au, hay) {
            // Alias matches rank slightly below literal matches of equal strength.
            let adj = sc - 90;
            if best.as_ref().is_none_or(|b| adj > b.0) {
                best = Some((adj, idx));
            }
        }
    }
    best
}

fn score_raw_chars(
    needle: &[char],
    raw_upper: &[bool],
    hay: &PreparedText,
) -> Option<(i32, Vec<usize>)> {
    if needle.is_empty() || hay.is_empty() {
        return None;
    }

    // 1. Exact folded full string match.
    if hay.folded == needle {
        let indices = hay.orig_idx.clone();
        return Some((2_200, indices));
    }

    // 2. Prefix match.
    if hay.folded.len() >= needle.len() && hay.folded[..needle.len()] == *needle {
        let indices = hay.orig_idx[..needle.len()].to_vec();
        let bonus = 1_550 - (hay.folded.len() as i32) / 2;
        return Some((bonus, indices));
    }

    // 3. Contiguous substring match (favoring word-start hits).
    if let Some((start, at_boundary)) = find_substring(&hay.folded, &hay.boundary, needle) {
        let end = start + needle.len();
        let indices = hay.orig_idx[start..end].to_vec();
        let base = if at_boundary { 1_180 } else { 880 };
        let bonus = base - (start as i32) * 2 - (hay.folded.len() as i32) / 2;
        return Some((bonus, indices));
    }

    // 4. Optimal subsequence alignment (DP preferring word boundaries & consecutive runs).
    if let Some((sub_score, indices)) = optimal_subsequence(needle, raw_upper, hay) {
        return Some((sub_score, indices));
    }

    // 5. Controlled 1-edit Damerau-Levenshtein typo tolerance on tokens >= 5 chars
    //    (prevents noisy 4-letter false positives like "kick" matching "tick").
    if needle.len() >= 5 {
        return typo_word_match(needle, hay);
    }

    None
}

fn find_substring(hay: &[char], boundaries: &[Boundary], needle: &[char]) -> Option<(usize, bool)> {
    if needle.is_empty() || hay.len() < needle.len() {
        return None;
    }
    let mut fallback = None;
    for start in 0..=(hay.len() - needle.len()) {
        if hay[start..start + needle.len()] == *needle {
            let at_boundary = matches!(boundaries[start], Boundary::Start | Boundary::Word);
            if at_boundary {
                return Some((start, true));
            }
            if fallback.is_none() {
                fallback = Some((start, false));
            }
        }
    }
    fallback
}

fn optimal_subsequence(
    needle: &[char],
    raw_upper: &[bool],
    hay: &PreparedText,
) -> Option<(i32, Vec<usize>)> {
    let m = needle.len();
    let n = hay.folded.len();
    if m > n || m == 0 {
        return None;
    }

    // Fast pre-check so non-matches return in O(n) without allocating DP tables.
    let mut qi = 0usize;
    for &hc in &hay.folded {
        if hc == needle[qi] {
            qi += 1;
            if qi == m {
                break;
            }
        }
    }
    if qi < m {
        return None;
    }

    // Bound table size for pathological long labels.
    if m * n > 8192 {
        return greedy_subsequence(needle, hay);
    }

    // DP[i][j] = best score matching needle[..=i] ending at hay position j (must match needle[i] == hay[j]).
    // Parent stores prev j for path reconstruction.
    const NEG: i32 = i32::MIN / 4;
    let mut scores = vec![NEG; m * n];
    let mut parent = vec![usize::MAX; m * n];

    for j in 0..n {
        if hay.folded[j] == needle[0] {
            let case_b = if raw_upper.first().copied().unwrap_or(false) && hay.upper_orig[j] {
                3
            } else {
                0
            };
            let bound_b = match hay.boundary[j] {
                Boundary::Start if j == 0 => 56,
                Boundary::Start => 42,
                Boundary::Word => 34,
                Boundary::Inner => 0,
            };
            let lead_pen = -((j as i32).min(18) * 2);
            scores[j] = 24 + bound_b + case_b + lead_pen;
        }
    }

    for i in 1..m {
        let mut best_prev_score = NEG;
        let mut best_prev_j = usize::MAX;
        for j in i..n {
            // Update running best valid predecessor `prev_j < j` from row `i - 1`.
            let prev = scores[(i - 1) * n + (j - 1)];
            if prev > best_prev_score {
                best_prev_score = prev;
                best_prev_j = j - 1;
            }
            if hay.folded[j] != needle[i] {
                continue;
            }
            let case_b = if raw_upper.get(i).copied().unwrap_or(false) && hay.upper_orig[j] {
                3
            } else {
                0
            };
            let bound_b = match hay.boundary[j] {
                Boundary::Start => 42,
                Boundary::Word => 34,
                Boundary::Inner => 0,
            };

            // Option A: transition directly from `j - 1` (consecutive match!).
            let direct_prev = scores[(i - 1) * n + (j - 1)];
            let direct_score = if direct_prev > NEG / 2 {
                direct_prev + 24 + 34 + bound_b / 2 + case_b
            } else {
                NEG
            };

            // Option B: transition from best previous match `best_prev_j < j`.
            let gap = if best_prev_j < j {
                (j - best_prev_j - 1) as i32
            } else {
                0
            };
            let gap_pen = gap.min(12) * 3;
            let best_jump_score = if best_prev_score > NEG / 2 {
                best_prev_score + 24 + bound_b + case_b - gap_pen
            } else {
                NEG
            };

            let idx = i * n + j;
            if direct_score >= best_jump_score && direct_score > NEG / 2 {
                scores[idx] = direct_score;
                parent[idx] = j - 1;
            } else if best_jump_score > NEG / 2 {
                scores[idx] = best_jump_score;
                parent[idx] = best_prev_j;
            }
        }
    }

    let mut best_end_j = None;
    let mut best_score = NEG;
    for j in (m - 1)..n {
        let sc = scores[(m - 1) * n + j];
        if sc > best_score {
            best_score = sc;
            best_end_j = Some(j);
        }
    }
    let mut cur_j = best_end_j?;
    let mut path = Vec::with_capacity(m);
    let mut positions = Vec::with_capacity(m);
    let end_j = cur_j;
    for i in (0..m).rev() {
        positions.push(cur_j);
        path.push(hay.orig_idx[cur_j]);
        if i > 0 {
            let p = parent[i * n + cur_j];
            if p == usize::MAX {
                return greedy_subsequence(needle, hay);
            }
            cur_j = p;
        }
    }
    let start_j = cur_j;
    path.reverse();
    positions.reverse();

    // Reject noisy long-distance subsequence matches across unrelated words unless all chars hit word starts (acronyms).
    let mut word_hits = 0usize;
    let mut consecutive = 0usize;
    let mut prev_pos: Option<usize> = None;
    for &pos in &positions {
        if matches!(hay.boundary[pos], Boundary::Start | Boundary::Word) {
            word_hits += 1;
        }
        if prev_pos == Some(pos.saturating_sub(1)) && pos > 0 {
            consecutive += 1;
        }
        prev_pos = Some(pos);
    }
    let span = end_j - start_j + 1;
    let gaps = span - m;
    let max_span = m * 3 + 4;
    let is_acronym = word_hits == m && m >= 2;
    if !is_acronym && (span > max_span || (gaps > m * 2 + 2 && consecutive == 0)) {
        return None;
    }

    let acronym_bonus = if is_acronym {
        150
    } else {
        (word_hits as i32) * 12
    };
    let total = (best_score + acronym_bonus - (n as i32) / 3).max(40);
    Some((total, path))
}

fn greedy_subsequence(needle: &[char], hay: &PreparedText) -> Option<(i32, Vec<usize>)> {
    let mut indices = Vec::with_capacity(needle.len());
    let mut qi = 0usize;
    let mut prev_pos = None;
    let mut score = 0i32;
    for (j, &hc) in hay.folded.iter().enumerate() {
        if hc == needle[qi] {
            score += 20;
            if prev_pos.is_some_and(|previous| previous + 1 == j) {
                score += 24;
            }
            if matches!(hay.boundary[j], Boundary::Start | Boundary::Word) {
                score += 28;
            }
            indices.push(hay.orig_idx[j]);
            prev_pos = Some(j);
            qi += 1;
            if qi == needle.len() {
                return Some((score.max(20), indices));
            }
        }
    }
    None
}

/// Bounded 1-edit Damerau-Levenshtein typo tolerance against individual words or whole prefixes.
fn typo_word_match(needle: &[char], hay: &PreparedText) -> Option<(i32, Vec<usize>)> {
    let mut best: Option<(i32, Vec<usize>)> = None;
    for w in &hay.words {
        let word = &hay.folded[w.start..w.end];
        if word.len().abs_diff(needle.len()) > 1 && word.len() < needle.len() {
            continue;
        }
        // Check full word OR word prefix of length `needle.len()` / `needle.len() +/- 1`.
        let candidates = [
            word.len(),
            (needle.len()).min(word.len()),
            (needle.len() + 1).min(word.len()),
            needle.len().saturating_sub(1).min(word.len()),
        ];
        for cand_len in candidates {
            if cand_len < 3 {
                continue;
            }
            let slice = &word[..cand_len];
            if damerau_bounded_1(needle, slice) {
                let prefix_pen = if cand_len < word.len() { 40 } else { 0 };
                let score = 90 - (w.start as i32) * 2 - prefix_pen - (hay.folded.len() as i32) / 6;
                let idx = hay.orig_idx[w.start..w.start + cand_len].to_vec();
                if best.as_ref().is_none_or(|b| score > b.0) {
                    best = Some((score.max(10), idx));
                }
                break;
            }
        }
    }
    best
}

/// Returns `true` iff Damerau-Levenshtein distance between `a` and `b` is <= 1 (assuming `a` and `b` differ).
fn damerau_bounded_1(a: &[char], b: &[char]) -> bool {
    let (m, n) = (a.len(), b.len());
    if m.abs_diff(n) > 1 {
        return false;
    }
    if m == n {
        let mut diff = Vec::new();
        for i in 0..m {
            if a[i] != b[i] {
                diff.push(i);
                if diff.len() > 2 {
                    return false;
                }
            }
        }
        return match diff.as_slice() {
            [] => true,
            [_] => true,                                                // 1 substitution
            [i, j] => *j == *i + 1 && a[*i] == b[*j] && a[*j] == b[*i], // 1 adjacent transposition
            _ => false,
        };
    }
    let (short, long) = if m < n { (a, b) } else { (b, a) };
    let (mut i, mut j, mut edits) = (0usize, 0usize, 0usize);
    while i < short.len() && j < long.len() {
        if short[i] == long[j] {
            i += 1;
            j += 1;
        } else {
            edits += 1;
            if edits > 1 {
                return false;
            }
            j += 1;
        }
    }
    true
}

/// Lightweight diacritic & case folding for Latin scripts common in DAW presets, plugins, and menus.
#[inline]
pub fn fold_char(c: char) -> char {
    let l = c.to_lowercase().next().unwrap_or(c);
    match l {
        'á' | 'à' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => 'a',
        'é' | 'è' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => 'e',
        'í' | 'ì' | 'î' | 'ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => 'i',
        'ó' | 'ò' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => 'o',
        'ú' | 'ù' | 'û' | 'ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => 'u',
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => 'c',
        'ñ' | 'ń' | 'ņ' | 'ň' => 'n',
        'ś' | 'ŝ' | 'ş' | 'š' | 'ß' => 's',
        'ź' | 'ż' | 'ž' => 'z',
        'ý' | 'ÿ' | 'ŷ' => 'y',
        'ď' | 'đ' => 'd',
        'ğ' | 'ĝ' | 'ġ' | 'ģ' => 'g',
        'ĥ' | 'ħ' => 'h',
        'ĵ' => 'j',
        'ķ' => 'k',
        'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => 'l',
        'ŕ' | 'ŗ' | 'ř' => 'r',
        'ť' | 'ţ' | 'ŧ' => 't',
        'ŵ' => 'w',
        _ => l,
    }
}

fn alias_targets(tok: &str) -> &'static [&'static str] {
    match tok {
        "plg" | "plug" | "plugs" => &["plugin", "plugins"],
        "mgr" | "mngr" => &["manager"],
        "inst" => &["install", "instrument", "instruments"],
        "vst" | "vst2" | "vst3" | "clap" => &["plugin", "plugins"],
        "aud" => &["audio"],
        "buf" | "buff" => &["buffer", "buffer length"],
        "exp" => &["export"],
        "wav" | "wave" => &["audio", "wave", "wav"],
        "pno" => &["piano"],
        "rl" => &["roll"],
        "hz" => &["haze", "hazeum"],
        "hzum" => &["hazeum"],
        "fx" => &["effect", "effects", "mixer"],
        "gen" => &["generator", "instrument"],
        "cfg" | "conf" | "pref" | "prefs" | "opt" | "opts" | "set" => {
            &["settings", "preferences", "options"]
        }
        "lat" => &["latency"],
        "sr" => &["sample rate"],
        "rec" => &["record", "recording"],
        "kbd" | "kb" | "keys" | "keybind" | "keybinds" => &["keyboard", "shortcuts"],
        "sc" => &["shortcuts"],
        "thm" => &["theme", "themes", "appearance"],
        "dir" | "dirs" | "fld" => &["folder", "folders", "directory"],
        "dev" => &["device"],
        "drv" => &["driver"],
        "cmd" => &["command"],
        "pal" => &["palette"],
        "pat" => &["pattern", "patterns"],
        "trk" => &["track", "tracks"],
        "mx" => &["mixer"],
        "pl" => &["playlist"],
        "cr" => &["channel rack"],
        "vol" => &["volume"],
        "vel" => &["velocity"],
        "quant" => &["quantize"],
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn examples_and_aliases_rank_cleanly() {
        assert!(fuzzy_match("plg mgr", "Plugin Manager", "Plugins").is_some());
        assert!(fuzzy_match("inst vst", "Install plugin...", "Plugins VST3 CLAP VST2").is_some());
        assert!(fuzzy_match("aud buf", "Buffer length", "Audio device latency").is_some());
        assert!(fuzzy_match("exp wav", "Export audio...", "File > Export WAV MP3 FLAC").is_some());
        assert!(fuzzy_match("pno rl", "Piano Roll", "View").is_some());
        assert!(fuzzy_match("hzum", "Hazeum", "Builtin Effect").is_some());
    }

    #[test]
    fn exact_beats_prefix_beats_substring_beats_subseq_beats_typo() {
        let exact = fuzzy_match("piano roll", "Piano Roll", "").unwrap().score;
        let prefix = fuzzy_match("piano", "Piano Roll", "").unwrap().score;
        let substr = fuzzy_match("roll", "Piano Roll", "").unwrap().score;
        let subseq = fuzzy_match("pno rl", "Piano Roll", "").unwrap().score;
        let typo = fuzzy_match("pinao", "Piano Roll", "").unwrap().score;
        assert!(exact > prefix);
        assert!(prefix > substr);
        assert!(substr > subseq);
        assert!(subseq > typo);
    }

    #[test]
    fn handles_unicode_accents_and_highlights_original_indices() {
        let m = fuzzy_match("cafe", "Café Synth", "").expect("folded match");
        assert_eq!(m.title_indices, vec![0, 1, 2, 3]);
        let m2 = fuzzy_match("ação", "Acao Rápida", "").expect("reverse folded match");
        assert_eq!(m2.title_indices, vec![0, 1, 2, 3]);
    }

    #[test]
    fn acronym_highlights_word_starts() {
        let m = fuzzy_match("pm", "Plugin Manager", "").unwrap();
        assert_eq!(m.title_indices, vec![0, 7]);
    }

    #[test]
    fn greedy_matching_can_start_at_the_first_character() {
        let text = PreparedText::new("abc");
        let (_, indices) = greedy_subsequence(&['a', 'c'], &text).unwrap();
        assert_eq!(indices, [0, 2]);
    }

    #[test]
    fn bounded_typo_tolerance_works_only_for_longer_tokens() {
        assert!(fuzzy_match("plugni", "Plugin Manager", "").is_some());
        assert!(fuzzy_match("revreb", "Space Reverb", "").is_some());
        assert!(fuzzy_match("revarb", "Space Reverb", "").is_some());
        assert!(fuzzy_match("rverb", "Space Reverb", "").is_some());
        assert!(fuzzy_match("xyz", "Plugin Manager", "").is_none());
        assert!(fuzzy_match("bzz", "Cut below 20 Hz and above 18 kHz", "").is_none());
    }

    #[test]
    fn usage_history_boosts_recent_moderately_without_overriding_relevance() {
        let mut h = UsageHistory::new(16);
        h.record("cmd:old");
        h.record("cmd:recent");
        assert!(h.boost("cmd:recent") > h.boost("cmd:old"));
        assert!(h.boost("cmd:recent") <= 140);
    }
}
