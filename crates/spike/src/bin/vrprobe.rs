//! Asks the `player` endpoint as the Quest's `YouTube` app at the versions given, to see whether a newer version is
//! served where an older one is asked to prove it is not a bot. `vrprobe <video id> <version>...`
use anyhow::Result;
use pyxee_sources::innertube::visitor_data;
use serde_json::{Value, json};

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let id = args.next().unwrap_or_else(|| "by4SYYWlhEs".into());
    let visitor = visitor_data();
    for version in args {
        let ua = format!(
            "com.google.android.apps.youtube.vr.oculus/{version} (Linux; U; Android 12L; eureka-user Build/SQ3A.220605.009.A1) gzip"
        );
        let mut client = json!({"clientName":"ANDROID_VR","clientVersion":version,"deviceMake":"Oculus","deviceModel":"Quest 3",
            "osName":"Android","osVersion":"12L","androidSdkVersion":"32","userAgent":ua,"hl":"en","gl":"US"});
        if let Some(v) = &visitor {
            client["visitorData"] = json!(v);
        }
        let body = json!({"context":{"client":client},"videoId":id,"contentCheckOk":true,"racyCheckOk":true});
        let mut req = ureq::post("https://www.youtube.com/youtubei/v1/player?prettyPrint=false")
            .config()
            .http_status_as_error(false)
            .build()
            .header("User-Agent", &ua)
            .header("Content-Type", "application/json")
            .header("X-YouTube-Client-Name", "28")
            .header("X-YouTube-Client-Version", &version);
        if let Some(v) = &visitor {
            req = req.header("X-Goog-Visitor-Id", v.as_str());
        }
        let v: Value = serde_json::from_str(
            &req.send(body.to_string())?
                .body_mut()
                .with_config()
                .limit(16 << 20)
                .read_to_string()?,
        )?;
        let audio = v["streamingData"]["adaptiveFormats"]
            .as_array()
            .map_or(0, |a| {
                a.iter()
                    .filter(|f| {
                        f["mimeType"]
                            .as_str()
                            .is_some_and(|m| m.starts_with("audio/"))
                            && f["url"].is_string()
                    })
                    .count()
            });
        if let Some(f) = v["streamingData"]["adaptiveFormats"]
            .as_array()
            .and_then(|a| {
                a.iter()
                    .filter(|f| {
                        f["mimeType"]
                            .as_str()
                            .is_some_and(|m| m.starts_with("audio/webm"))
                            && f["url"].is_string()
                    })
                    .max_by_key(|f| f["bitrate"].as_u64())
            })
        {
            let url = f["url"].as_str().unwrap_or_default();
            let names: Vec<&str> = url
                .split('?')
                .nth(1)
                .unwrap_or("")
                .split('&')
                .filter_map(|p| p.split('=').next())
                .collect();
            println!("  url parameters: {}", names.join(","));
            let len: u64 = f["contentLength"]
                .as_str()
                .and_then(|l| l.parse().ok())
                .unwrap_or(0);
            let chunk = 512 * 1024;
            let mut at = 0;
            let mut outcome = String::from("whole song read");
            while at < len {
                let end = (at + chunk - 1).min(len - 1);
                let r = ureq::get(&format!("{url}&range={at}-{end}"))
                    .config()
                    .http_status_as_error(false)
                    .build()
                    .header("User-Agent", &ua)
                    .call()?;
                let code = r.status().as_u16();
                if code != 200 && code != 206 {
                    outcome = format!("HTTP {code} at byte {at} of {len}");
                    break;
                }
                at = end + 1;
            }
            println!("  sequential read ({len} bytes in 512 KB parts): {outcome}");
        }
        println!(
            "ANDROID_VR {version:9} {} {} | audio with url {audio}",
            v["playabilityStatus"]["status"].as_str().unwrap_or("-"),
            v["playabilityStatus"]["reason"].as_str().unwrap_or("")
        );
        std::thread::sleep(std::time::Duration::from_secs(3));
    }
    Ok(())
}
