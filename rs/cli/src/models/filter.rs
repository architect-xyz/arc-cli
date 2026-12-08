//! Filters on the model list that a tool reads.
//!
//! The exchange narrows `/v1/models` and `/v1/codex/models` by query
//! parameters. This module checks what a person typed and makes the one query
//! string that the harness plans use. The exchange applies the filters. The
//! check here only catches a typo before the tool starts.

use anyhow::{Result, bail};
use std::collections::BTreeMap;

/// The filters the exchange reads, in the order the query string writes them.
/// They are the filters of the models page.
pub const KEYS: [&str; 17] = [
    "cost_tier",
    "provider",
    "creator",
    "family",
    "feature",
    "kind",
    "input",
    "output",
    "region",
    "min_context",
    "min_score",
    "max_input_price",
    "max_output_price",
    "listed_within_days",
    "contested",
    "byok",
    "model",
];

/// The filters that a request to a router model or a preset keeps. The
/// exchange keeps such a name in a list that only these filters narrow.
const ROUTE_KEYS: [&str; 4] = ["family", "feature", "kind", "model"];

pub const TIERS: [&str; 6] = ["any", "low", "medium", "high", "xhigh", "max"];

/// The kinds of input that a model can read. `text` is always there.
pub const INPUTS: [&str; 5] = ["text", "image", "audio", "file", "video"];

/// The kinds of output that a model can write.
pub const OUTPUTS: [&str; 6] = ["text", "image", "audio", "video", "embedding", "decision"];

/// The values of a flag. The exchange also reads `1`, `yes` and `on` as true, and `0`, `no`
/// and `off` as false. This module writes the first form.
const FLAGS: [&str; 2] = ["true", "false"];

/// Each kind of job: its wire name, and the name that `GET /v1/models` reads in the
/// `kind` filter. The filter name must stay, because an older exchange knows only that
/// form. `scripts/check-cli-contract.py` compares this table with the exchange.
const KINDS: [(&str, &str); 8] = [
    ("chat", "text"),
    ("image_generation", "image"),
    ("audio_speech", "speech"),
    ("video_generation", "video"),
    ("embedding", "embedding"),
    ("decision", "decision"),
    ("audio_transcription", "transcription"),
    ("audio_generation", "sound"),
];

/// The kinds that the `kind` filter takes.
pub fn kinds() -> Vec<&'static str> {
    KINDS.iter().map(|(_, word)| *word).collect()
}

/// The filter name for a name: the filter name, the wire name of the kind
/// (`image_generation`), or the plural that the models page address has used.
fn parse_kind(text: &str) -> Option<&'static str> {
    let singular = match text {
        "images" | "embeddings" | "transcriptions" => &text[..text.len() - 1],
        _ => text,
    };
    KINDS
        .iter()
        .find(|(wire, word)| *wire == singular || *word == singular)
        .map(|(_, word)| *word)
}

/// The values that a filter accepts, or `None` where any value is allowed. A name, a glob
/// and a number are not a list. `feature` is not one either: the exchange adds the
/// parameters that a model can support, such as `input.image`.
pub fn choices(key: &str) -> Option<Vec<&'static str>> {
    match key {
        "kind" => Some(kinds()),
        "cost_tier" => Some(TIERS.to_vec()),
        "input" => Some(INPUTS.to_vec()),
        "output" => Some(OUTPUTS.to_vec()),
        "contested" | "byok" => Some(FLAGS.to_vec()),
        _ => None,
    }
}

/// The lines of help that list the keys and the values that each key takes.
pub fn help() -> String {
    let mut text = String::from("Keys:");
    for key in KEYS {
        match choices(key) {
            Some(values) => text.push_str(&format!("\n  {key}: {}", values.join(", "))),
            None => text.push_str(&format!("\n  {key}")),
        }
    }
    text.push_str(
        "\nThe kind also takes the wire name, such as image_generation. A key with no list takes \
         any name, glob or number.",
    );
    text
}

/// Makes one query string from the parts a person typed, such as
/// `cost_tier=low provider=acme,rival`. A part can also be a query string
/// (`cost_tier=low&provider=acme`) or a link to the models page. Returns
/// `None` when no filter is set. An empty value sets none, as it does on the
/// exchange. A later part replaces the same key of an earlier one.
pub fn normalize(parts: &[String]) -> Result<Option<String>> {
    normalize_with_notes(parts).map(|(query, _)| query)
}

/// [`normalize`], and the names in a link that are not filters. The models
/// page keeps its own settings in the address, such as the sort order, and a
/// pasted link carries them along. A typed `key=value` with an unknown key is
/// still a mistake, because it is a typo.
pub fn normalize_with_notes(parts: &[String]) -> Result<(Option<String>, Vec<String>)> {
    let mut ignored: Vec<String> = vec![];
    let mut filters: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for part in parts {
        let link = is_link(part);
        // A shell that keeps `\?` and `\=` hands over the backslashes. No address
        // holds one, so a pasted link loses them.
        let unescaped;
        let part = if link && part.contains('\\') {
            unescaped = part.replace('\\', "");
            &unescaped
        } else {
            part
        };
        let query = part
            .split('#')
            .next()
            .unwrap_or_default()
            .rsplit_once('?')
            .map_or(part.as_str(), |(_, query)| query);
        for pair in query.split('&').filter(|pair| !pair.trim().is_empty()) {
            let Some((key, value)) = pair.split_once('=') else {
                if link {
                    ignored.push(pair.to_string());
                    continue;
                }
                bail!("`{pair}` is not a filter; write `key=value`, such as `cost_tier=low`");
            };
            let (key, value) = if link {
                (decode(key), decode(value))
            } else {
                (key.to_string(), value.to_string())
            };
            let key = key.trim().to_lowercase();
            let (key, value) = if link {
                page_name(&key, &value)
            } else {
                (key, value)
            };
            if link && key == "tab" {
                continue;
            }
            let Some(key) = KEYS.into_iter().find(|known| *known == key) else {
                if link {
                    ignored.push(key);
                    continue;
                }
                bail!("unknown filter `{key}`; choose one of: {}", KEYS.join(", "));
            };
            let values = value
                .split(',')
                .map(|item| item.trim().to_lowercase())
                .filter(|item| !item.is_empty())
                .map(|item| canonical(key, &item))
                .collect::<Result<Vec<_>>>()?;
            filters.insert(key, values);
        }
    }
    let query: Vec<String> = KEYS
        .into_iter()
        .filter_map(|key| {
            let values = filters.get(key).filter(|values| !values.is_empty())?;
            Some(format!("{key}={}", values.join(",")))
        })
        .collect();
    ignored.sort();
    ignored.dedup();
    Ok(((!query.is_empty()).then(|| query.join("&")), ignored))
}

/// Whether the text is the address of a page, or the end of one. A bare
/// `key=value` has no `?` and no scheme.
fn is_link(part: &str) -> bool {
    let part = part.trim();
    part.contains("://") || part.starts_with('/') || part.starts_with('?')
}

/// The page and the API spell two filters differently: the page searches with
/// `q`, and its tab is the `kind`. The `byok` tab is the `byok` filter. `all`
/// and `decisions` are tabs that hold no kind of job.
fn page_name(key: &str, value: &str) -> (String, String) {
    match key {
        "q" => ("model".to_string(), search_glob(value)),
        "tab" => match value.to_lowercase().as_str() {
            "text" | "image" | "video" | "speech" | "embedding" => {
                ("kind".to_string(), value.to_lowercase())
            }
            "byok" => ("byok".to_string(), "true".to_string()),
            _ => ("tab".to_string(), String::new()),
        },
        _ => (key.to_string(), value.to_string()),
    }
}

/// The `model` glob for the page's search text. The page finds a model by the
/// words of `q`, with any separators between them. The API's `model` is a glob
/// on the whole id, so `deepseek v4` becomes `*deepseek*v4*`. The glob keeps
/// the order of the words, but the page does not.
fn search_glob(q: &str) -> String {
    let words: Vec<String> = q
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_string)
        .collect();
    if words.is_empty() {
        String::new()
    } else {
        format!("*{}*", words.join("*"))
    }
}

/// Reads `%2C` and `+` in a link.
fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
                match u8::from_str_radix(hex, 16) {
                    Ok(byte) => {
                        out.push(byte);
                        i += 2;
                    }
                    Err(_) => out.push(b'%'),
                }
            }
            byte => out.push(byte),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The part of a query that a router model or a preset keeps, or `None` when
/// no such part is set. With it, the exchange lists `architect.auto` for
/// `kind=image&cost_tier=low`, because Auto buys images, and leaves it out
/// for `kind=embedding`.
pub fn route_part(query: &str) -> Option<String> {
    let kept: Vec<&str> = query
        .split('&')
        .filter(|pair| {
            pair.split_once('=')
                .is_some_and(|(key, _)| ROUTE_KEYS.contains(&key))
        })
        .collect();
    (!kept.is_empty()).then(|| kept.join("&"))
}

/// The saved query as key and value pairs. The query was checked when it was
/// saved, so a pair that does not parse is dropped.
pub fn parse(query: &str) -> BTreeMap<String, String> {
    query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect()
}

/// Checks one value and returns the form that the exchange reads. A value stays plain text,
/// so it needs no quoting in a shell, a URL, a header or a TOML string.
fn canonical(key: &str, value: &str) -> Result<String> {
    if !value
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "._*:/@+-".contains(c))
    {
        bail!("`{value}` is not a valid {key}; use letters, digits and `. _ * : / @ + -`");
    }
    let Some(allowed) = choices(key) else {
        return Ok(value.to_string());
    };
    let found = match key {
        "kind" => parse_kind(value),
        "contested" | "byok" => match value {
            "true" | "1" | "yes" | "on" => Some("true"),
            "false" | "0" | "no" | "off" => Some("false"),
            _ => None,
        },
        _ => allowed.iter().copied().find(|item| *item == value),
    };
    match found {
        Some(found) => Ok(found.to_string()),
        None => bail!(
            "unknown {key} `{value}`; choose one of: {}",
            allowed.join(", ")
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn normalized(parts: &[&str]) -> Result<Option<String>> {
        normalize(
            &parts
                .iter()
                .map(|part| part.to_string())
                .collect::<Vec<_>>(),
        )
    }

    #[test]
    fn byok_is_a_flag_like_contested() {
        assert_eq!(
            normalized(&["byok=yes", "cost_tier=low"])
                .unwrap()
                .as_deref(),
            Some("cost_tier=low&byok=true")
        );
        assert_eq!(
            normalized(&["byok=false"]).unwrap().as_deref(),
            Some("byok=false")
        );
        assert!(normalized(&["byok=maybe"]).is_err());
    }

    #[test]
    fn a_pasted_url_or_query_works() {
        let expected = Some("cost_tier=low&provider=acme".to_string());
        assert_eq!(
            normalized(&["/models?cost_tier=&provider=acme&cost_tier=low"]).unwrap(),
            expected
        );
        assert_eq!(
            normalized(&["?cost_tier=low&provider=acme"]).unwrap(),
            expected
        );
    }

    #[test]
    fn a_link_from_the_models_page_is_read() {
        let link = "https://app.x.test/models?q=qwen&tab=text&provider=acme%2Crival&min_context=128k&sort=price&view=flat#top";
        let (query, ignored) = normalize_with_notes(&[link.to_string()]).unwrap();
        assert_eq!(
            query.as_deref(),
            Some("provider=acme,rival&kind=text&min_context=128k&model=*qwen*")
        );
        assert_eq!(ignored, ["sort", "view"]);
    }

    #[test]
    fn the_search_words_of_a_link_become_one_model_glob() {
        for link in [
            "/models?q=DeepSeek+V4",
            "/models?q=deepseek%20v4",
            "/models?q=deepseek-v4",
        ] {
            assert_eq!(
                normalized(&[link]).unwrap().as_deref(),
                Some("model=*deepseek*v4*"),
                "{link}"
            );
        }
        assert_eq!(normalized(&["/models?q=+-+"]).unwrap(), None);
    }

    #[test]
    fn a_tab_that_is_not_a_kind_adds_no_filter() {
        let (query, ignored) =
            normalize_with_notes(&["/models?tab=decisions&cost_tier=low".to_string()]).unwrap();
        assert_eq!(query.as_deref(), Some("cost_tier=low"));
        assert!(ignored.is_empty());
    }

    #[test]
    fn the_byok_tab_of_the_page_is_the_byok_filter() {
        for link in [
            "https://inference.ai.exchange/default/models?tab=byok",
            "https://inference.ai.exchange/default/models\\?tab\\=byok",
            "/models?tab=BYOK&sort=price",
        ] {
            assert_eq!(
                normalized(&[link]).unwrap().as_deref(),
                Some("byok=true"),
                "{link}"
            );
        }
    }

    #[test]
    fn a_typo_is_refused_before_the_tool_starts() {
        assert!(
            normalized(&["cost_teir=low"])
                .unwrap_err()
                .to_string()
                .contains("unknown filter")
        );
        assert!(
            normalized(&["cost_tier=urgent"])
                .unwrap_err()
                .to_string()
                .contains("urgent")
        );
        assert!(normalized(&["low"]).is_err());
        assert!(normalized(&["provider=a b"]).is_err());
        assert!(normalized(&["provider=a\"b"]).is_err());
    }

    #[test]
    fn every_kind_is_accepted_by_its_wire_name_and_its_filter_name() {
        for (wire, word) in KINDS {
            for name in [wire, word] {
                assert_eq!(
                    normalized(&[&format!("kind={name}")]).unwrap().as_deref(),
                    Some(format!("kind={word}").as_str()),
                    "{name}"
                );
            }
        }
    }

    #[test]
    fn the_names_that_the_models_page_wrote_before_still_work() {
        assert_eq!(
            normalized(&["kind=chat,images,embeddings,transcriptions"])
                .unwrap()
                .as_deref(),
            Some("kind=text,image,embedding,transcription")
        );
        let link = "/models?tab=speech&kind=image";
        assert_eq!(normalized(&[link]).unwrap().as_deref(), Some("kind=image"));
    }

    #[test]
    fn an_unknown_value_is_refused_with_the_valid_ones() {
        for (part, key, valid) in [
            ("kind=audio", "kind", "transcription"),
            ("cost_tier=urgent", "cost_tier", "xhigh"),
            ("input=embedding", "input", "file"),
            ("output=file", "output", "decision"),
            ("contested=maybe", "contested", "true, false"),
            ("/models?kind=audio", "kind", "transcription"),
        ] {
            let message = normalized(&[part]).unwrap_err().to_string();
            assert!(message.contains(&format!("unknown {key}")), "{message}");
            assert!(message.contains(valid), "{message}");
        }
    }

    #[test]
    fn a_flag_takes_every_form_that_the_exchange_reads() {
        for (given, written) in [("yes", "true"), ("1", "true"), ("off", "false")] {
            assert_eq!(
                normalized(&[&format!("contested={given}")])
                    .unwrap()
                    .as_deref(),
                Some(format!("contested={written}").as_str())
            );
        }
    }
}
