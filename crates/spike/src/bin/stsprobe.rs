//! Does `YouTube` serve the web and TV clients once they send the player's `signatureTimestamp`? Fetches the current
//! player script once, reads the timestamp, and asks the `player` endpoint as each client with and without it. Prints
//! the playability verdict and how the formats come (plain URL, URL needing the `n` answer, or a cipher), never an
//! address. `stsprobe [video id]`
use anyhow::{Context, Result, anyhow};
use pyxee_sources::innertube::{CLIENTS, request_body_with, visitor_data};
use serde_json::{Value, json};

fn get(url: &str) -> Result<String> {
    Ok(ureq::get(url)
        .header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36")
        .call()?
        .body_mut()
        .with_config()
        .limit(16 << 20)
        .read_to_string()?)
}

fn between<'a>(s: &'a str, start: &str, end: char) -> Option<&'a str> {
    let i = s.find(start)? + start.len();
    let rest = &s[i..];
    Some(&rest[..rest.find(end)?])
}

fn main() -> Result<()> {
    let id = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "by4SYYWlhEs".into());
    let api = get("https://www.youtube.com/iframe_api")?;
    let api = api.replace("\\/", "/");
    let version = between(&api, "/s/player/", '/')
        .context("no player version")?
        .to_string();
    println!("player version: {version}");
    let js = get(&format!(
        "https://www.youtube.com/s/player/{version}/player_ias.vflset/en_US/base.js"
    ))?;
    println!("base.js: {} KB", js.len() / 1024);
    let sts: u64 = ["signatureTimestamp:", "sts:"]
        .iter()
        .find_map(|k| {
            let i = js.find(k)? + k.len();
            let digits: String = js[i..].chars().take_while(char::is_ascii_digit).collect();
            digits.parse().ok()
        })
        .ok_or_else(|| anyhow!("no signatureTimestamp"))?;
    println!("signatureTimestamp: {sts}");
    let visitor = visitor_data();
    println!(
        "visitor id: {}",
        if visitor.is_some() { "used" } else { "none" }
    );
    for key in ["TVHTML5", "WEB_REMIX", "WEB"] {
        let c = CLIENTS.iter().find(|c| c.key == key).context("client")?;
        for with_sts in [false, true] {
            let mut body: Value =
                serde_json::from_str(&request_body_with(c, &id, visitor.as_deref()))?;
            if with_sts {
                body["playbackContext"] = json!({"contentPlaybackContext": {"signatureTimestamp": sts, "html5Preference": "HTML5_PREF_WANTS"}});
            }
            let host = if c.music_host {
                "music.youtube.com"
            } else {
                "www.youtube.com"
            };
            let mut req = ureq::post(&format!(
                "https://{host}/youtubei/v1/player?prettyPrint=false"
            ))
            .config()
            .http_status_as_error(false)
            .build()
            .header("User-Agent", c.user_agent)
            .header("Content-Type", "application/json")
            .header("X-YouTube-Client-Name", c.id)
            .header("X-YouTube-Client-Version", c.version)
            .header("Origin", &format!("https://{host}"))
            .header("Cookie", "SOCS=CAI");
            if let Some(v) = &visitor {
                req = req.header("X-Goog-Visitor-Id", v.as_str());
            }
            let text = req
                .send(body.to_string())?
                .body_mut()
                .with_config()
                .limit(16 << 20)
                .read_to_string()?;
            let v: Value = serde_json::from_str(&text)?;
            let ps = &v["playabilityStatus"];
            let formats: Vec<&Value> = v["streamingData"]["adaptiveFormats"]
                .as_array()
                .map_or_else(Vec::new, |a| a.iter().collect());
            let audio: Vec<&&Value> = formats
                .iter()
                .filter(|f| {
                    f["mimeType"]
                        .as_str()
                        .is_some_and(|m| m.starts_with("audio/"))
                })
                .collect();
            let plain = audio.iter().filter(|f| f["url"].is_string()).count();
            let with_n = audio
                .iter()
                .filter(|f| {
                    f["url"]
                        .as_str()
                        .is_some_and(|u| u.contains("&n=") || u.contains("?n="))
                })
                .count();
            let cipher = audio
                .iter()
                .filter(|f| f["signatureCipher"].is_string())
                .count();
            let sabr = v["streamingData"]["serverAbrStreamingUrl"].is_string();
            println!(
                "{key:10} sts={:5} {} {} | audio {} (url {plain}, n-param {with_n}, cipher {cipher}) sabr {sabr}",
                with_sts,
                ps["status"].as_str().unwrap_or("-"),
                ps["reason"].as_str().unwrap_or(""),
                audio.len()
            );
            std::thread::sleep(std::time::Duration::from_secs(3));
        }
    }
    Ok(())
}
