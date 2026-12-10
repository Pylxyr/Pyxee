// The JSON fixtures take their rows by value so that the call sites read like the literals they build.
#![allow(clippy::needless_pass_by_value)]

use super::*;
use crate::{ChartCountry, ExploreShelf, SearchFilter, SearchItem, TrackAlbum};
use pyxee_core::recording::recording_title;
use std::collections::HashSet;

fn text_run(t: &str) -> Value {
    json!({ "text": t })
}

fn link_run(t: &str) -> Value {
    json!({ "text": t, "navigationEndpoint": { "browseEndpoint": { "browseId": "UC1" } } })
}

/// A run that opens a release page, as song rows link their album.
fn album_run(t: &str, id: &str) -> Value {
    json!({ "text": t, "navigationEndpoint": { "browseEndpoint": {
        "browseId": id,
        "browseEndpointContextSupportedConfigs": { "browseEndpointContextMusicConfig": {
            "pageType": "MUSIC_PAGE_TYPE_ALBUM"
        } }
    } } })
}

fn row(id: Option<&str>, title: &str, details: Vec<Value>) -> Value {
    let mut item = json!({
        "flexColumns": [
            { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [ text_run(title) ] } } },
            { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": details } } },
        ],
        "thumbnail": { "musicThumbnailRenderer": { "thumbnail": { "thumbnails": [
            { "url": "https://lh3.googleusercontent.com/abc=w60-h60-l90-rj", "width": 60 },
            { "url": "https://lh3.googleusercontent.com/abc=w120-h120-l90-rj", "width": 120 },
        ] } } },
    });
    if let Some(id) = id {
        item["playlistItemData"] = json!({ "videoId": id });
    }
    json!({ "musicResponsiveListItemRenderer": item })
}

fn answer(rows: Vec<Value>) -> String {
    json!({ "contents": { "tabbedSearchResultsRenderer": { "tabs": [ { "tabRenderer": { "content": {
        "sectionListRenderer": { "contents": [ { "musicShelfRenderer": { "contents": rows } } ] }
    } } } ] } } })
    .to_string()
}

fn tracks(body: &str) -> Vec<TrackInfo> {
    parse_songs(body)
        .unwrap()
        .into_iter()
        .map(|i| match i {
            SearchItem::Track(t) => t,
            other => panic!("not a track: {other:?}"),
        })
        .collect()
}

fn song(id: &str, title: &str, artist: &str, album: &str, length: &str) -> Value {
    row(
        Some(id),
        title,
        vec![
            link_run(artist),
            text_run(" • "),
            album_run(album, "MPREb_album"),
            text_run(" • "),
            text_run(length),
        ],
    )
}

#[test]
fn a_song_row_gives_title_artist_length_and_a_large_cover() {
    let t = tracks(&answer(vec![song(
        "abc12345678",
        "Neon Harbor",
        "Lowtide",
        "Night Shift",
        "3:45",
    )]));
    assert_eq!(t.len(), 1);
    assert_eq!(t[0].key, "yt:abc12345678");
    assert_eq!(t[0].title, "Neon Harbor");
    assert_eq!(t[0].artist, "Lowtide");
    assert_eq!(t[0].duration_ms, Some(225_000));
    assert_eq!(
        t[0].thumbnail.as_deref(),
        Some("https://lh3.googleusercontent.com/abc=w544-h544-l90-rj")
    );
    assert_eq!(
        t[0].album,
        Some(TrackAlbum {
            title: "Night Shift".into(),
            id: Some("MPREb_album".into())
        })
    );
}

#[test]
fn a_song_rows_album_is_the_run_that_opens_a_release_in_any_column() {
    // A playlist or artist-page row: title, artist, then the album in a column of its own.
    let mut in_column = row(
        Some("abc12345678"),
        "Neon Harbor",
        vec![link_run("Lowtide")],
    );
    in_column["musicResponsiveListItemRenderer"]["flexColumns"].as_array_mut().unwrap().push(json!({
        "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [ album_run("Night Shift", "MPREb_ns") ] } }
    }));
    // A video row links only its channel: no album.
    let video = row(
        Some("vid12345678"),
        "Live at the pier",
        vec![
            link_run("Lowtide"),
            text_run(" • "),
            text_run("2.1M views"),
            text_run(" • "),
            text_run("4:01"),
        ],
    );
    // A release link without the album mark still counts by its id; an id that is not plain is not kept.
    let unmarked = row(
        Some("unm12345678"),
        "B-side",
        vec![
            link_run("Lowtide"),
            text_run(" • "),
            json!({ "text": "Rarities", "navigationEndpoint": { "browseEndpoint": { "browseId": "MPREb_r" } } }),
        ],
    );
    let odd = row(
        Some("odd12345678"),
        "Odd",
        vec![
            link_run("Lowtide"),
            text_run(" • "),
            album_run("Strange", "MPREb_../x"),
        ],
    );
    let t = tracks(&answer(vec![in_column, video, unmarked, odd]));
    let albums: Vec<Option<(&str, Option<&str>)>> = t
        .iter()
        .map(|t| {
            t.album
                .as_ref()
                .map(|a| (a.title.as_str(), a.id.as_deref()))
        })
        .collect();
    assert_eq!(
        albums,
        [
            Some(("Night Shift", Some("MPREb_ns"))),
            None,
            Some(("Rarities", Some("MPREb_r"))),
            Some(("Strange", None)),
        ]
    );
}

#[test]
fn several_artists_are_kept_as_the_website_writes_them() {
    let details = vec![
        link_run("Ana"),
        text_run(", "),
        link_run("Ben"),
        text_run(" & "),
        link_run("Cy"),
        text_run(" • "),
        link_run("Album"),
        text_run(" • "),
        text_run("1:02:03"),
    ];
    let t = tracks(&answer(vec![row(Some("duet0000001"), "Duet", details)]));
    assert_eq!(t[0].artist, "Ana, Ben & Cy");
    assert_eq!(t[0].duration_ms, Some(3_723_000));
}

#[test]
fn a_leading_type_label_is_not_taken_for_the_artist() {
    let details = vec![
        text_run("Song"),
        text_run(" • "),
        link_run("Lowtide"),
        text_run(" • "),
        link_run("Album"),
        text_run(" • "),
        text_run("2:10"),
    ];
    let t = tracks(&answer(vec![row(Some("lab00000001"), "Label", details)]));
    assert_eq!(t[0].artist, "Lowtide");
    assert_eq!(t[0].duration_ms, Some(130_000));
}

#[test]
fn rows_without_a_playable_id_or_title_are_skipped_and_repeats_are_dropped() {
    let t = tracks(&answer(vec![
        song("one00000001", "One", "A", "X", "1:00"),
        row(None, "No id", vec![link_run("A")]),
        song("bad id/..", "Bad id", "A", "X", "1:00"),
        song("one00000001", "One again", "A", "X", "1:00"),
        row(Some("notitle0001"), "  ", vec![link_run("A")]),
        song("two00000002", "Two", "B", "Y", "2:00"),
    ]));
    let keys: Vec<&str> = t.iter().map(|t| t.key.as_str()).collect();
    assert_eq!(keys, ["yt:one00000001", "yt:two00000002"]);
}

#[test]
fn a_row_with_no_artist_or_length_still_lists_with_what_it_has() {
    let t = tracks(&answer(vec![row(Some("bare0000001"), "Bare", vec![])]));
    assert_eq!(t[0].artist, UNKNOWN_ARTIST);
    assert_eq!(t[0].duration_ms, None);
    let t = tracks(&answer(vec![row(
        Some("len00000001"),
        "Only a length",
        vec![text_run("4:00")],
    )]));
    assert_eq!(t[0].artist, UNKNOWN_ARTIST);
    assert_eq!(t[0].duration_ms, Some(240_000));
}

#[test]
fn other_shelves_and_unexpected_answers_do_not_break_parsing() {
    assert_eq!(tracks("{}"), [] as [TrackInfo; 0]);
    assert_eq!(
        tracks(r#"{"contents":{"x":[{"musicShelfRenderer":{}}]}}"#),
        [] as [TrackInfo; 0]
    );
    assert!(matches!(parse_songs("<html>"), Err(SourceError::Parse(_))));
}

#[test]
fn clock_text_is_read_strictly() {
    assert_eq!(clock_ms("0:59"), Some(59_000));
    assert_eq!(clock_ms(" 12:05 "), Some(725_000));
    for bad in ["", "3", "3:7x", "3:60", "1:2:3:4", "0:00", "Album", "1:002"] {
        assert_eq!(clock_ms(bad), None, "{bad:?}");
    }
}

#[test]
fn covers_are_enlarged_only_on_googles_image_hosts_in_the_known_shape() {
    assert_eq!(
        enlarge("https://lh3.googleusercontent.com/x=w226-h226-l90-rj"),
        "https://lh3.googleusercontent.com/x=w544-h544-l90-rj"
    );
    assert_eq!(
        enlarge("https://yt3.ggpht.com/y=w60-h60"),
        "https://yt3.ggpht.com/y=w544-h544"
    );
    for same in [
        "https://i.ytimg.com/vi/abc/hqdefault.jpg?sqp=-oaymw=w60-h60",
        "https://lh3.googleusercontent.com/x=s120",
        "https://lh3.googleusercontent.com/x=w60",
        "https://lh3.googleusercontent.com/x=w-h60",
        "https://lh3.googleusercontent.com/x=w60-h",
    ] {
        assert_eq!(enlarge(same), same);
    }
}

#[test]
#[expect(
    clippy::duration_suboptimal_units,
    reason = "Unix timestamps are read in seconds"
)]
fn the_client_version_is_yesterdays_date() {
    // 2026-10-21 15:30 UTC
    let now = UNIX_EPOCH + Duration::from_secs(1_792_596_600);
    assert_eq!(client_version(now), "1.20261020.01.00");
    // The first day of a year and a leap day.
    let jan1 = UNIX_EPOCH + Duration::from_secs(1_767_225_600 + 3600); // 2026-01-01 01:00
    assert_eq!(client_version(jan1), "1.20251231.01.00");
    let mar1 = UNIX_EPOCH + Duration::from_secs(1_709_251_200 + 3600); // 2024-03-01 01:00
    assert_eq!(client_version(mar1), "1.20240229.01.00");
    assert_eq!(client_version(UNIX_EPOCH), "1.19691231.01.00");
}

#[test]
fn the_request_asks_for_the_songs_tab_with_the_query() {
    let body: Value = serde_json::from_str(&request_body("low tide", UNIX_EPOCH)).unwrap();
    assert_eq!(body["query"], "low tide");
    assert_eq!(body["params"], SONGS_PARAMS);
    assert_eq!(body["context"]["client"]["clientName"], "WEB_REMIX");
}

#[test]
fn fetching_posts_the_query_and_returns_the_songs_up_to_the_limit() {
    let rows = (0..5)
        .map(|i| {
            song(
                &format!("id{i:09}"),
                &format!("Song {i}"),
                "Lowtide",
                "LP",
                "3:00",
            )
        })
        .collect();
    let (url, request) = testserver::once(200, &answer(rows));
    let items = fetch_songs(&url, "low tide", 3).unwrap();
    assert_eq!(items.len(), 3);
    let sent = request.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(sent.starts_with("POST /youtubei/v1/search"), "{sent}");
    assert!(
        sent.contains(SONGS_PARAMS) && sent.contains("low tide"),
        "{sent}"
    );
    assert!(sent.to_lowercase().contains("socs=cai"), "{sent}");
}

#[test]
fn http_failures_are_told_apart() {
    let (url, _) = testserver::once(429, "{}");
    assert_eq!(fetch_songs(&url, "x", 5), Err(SourceError::RateLimited));
    let (url, _) = testserver::once(403, "{}");
    assert!(matches!(
        fetch_songs(&url, "x", 5),
        Err(SourceError::Failed(_))
    ));
    let (url, _) = testserver::once(200, "<html>");
    assert!(matches!(
        fetch_songs(&url, "x", 5),
        Err(SourceError::Parse(_))
    ));
    // Nothing is listening on a port that was just released.
    let gone = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        format!("http://{}/", l.local_addr().unwrap())
    };
    assert_eq!(fetch_songs(&gone, "x", 5), Err(SourceError::Offline));
}

// ------------------------------------------------------------- Explore

fn carousel(title: &str, items: Vec<Value>) -> Value {
    json!({ "musicCarouselShelfRenderer": {
        "header": { "musicCarouselShelfBasicHeaderRenderer": { "title": { "runs": [
            { "text": title, "navigationEndpoint": { "browseEndpoint": { "browseId": "VLOLAK5uy_x" } } }
        ] } } },
        "contents": items
    } })
}

fn explore_answer(sections: Vec<Value>) -> String {
    json!({ "contents": { "singleColumnBrowseResultsRenderer": { "tabs": [ { "tabRenderer": { "content": {
        "sectionListRenderer": { "contents": sections }
    } } } ] } } })
    .to_string()
}

/// A row as the Explore page lists it: no `playlistItemData`, the title links to the song.
fn page_row(id: &str, title: &str, artist: &str, views: &str) -> Value {
    json!({ "musicResponsiveListItemRenderer": {
        "flexColumns": [
            { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [
                { "text": title, "navigationEndpoint": { "watchEndpoint": { "videoId": id } } }
            ] } } },
            { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [
                link_run(artist), text_run(" • "), text_run(views)
            ] } } },
        ],
        "thumbnail": { "musicThumbnailRenderer": { "thumbnail": { "thumbnails": [
            { "url": "https://lh3.googleusercontent.com/t=w120-h120-l90-rj", "width": 120 },
        ] } } },
    } })
}

fn album_card(browse_id: &str, title: &str, subtitle: Vec<Value>) -> Value {
    json!({ "musicTwoRowItemRenderer": {
        "title": { "runs": [
            { "text": title, "navigationEndpoint": { "browseEndpoint": { "browseId": browse_id } } }
        ] },
        "subtitle": { "runs": subtitle },
        "thumbnailRenderer": { "musicThumbnailRenderer": { "thumbnail": { "thumbnails": [
            { "url": "https://lh3.googleusercontent.com/a=w226-h226-l90-rj", "width": 226 },
        ] } } },
    } })
}

fn video_card(id: &str, title: &str, subtitle: Vec<Value>) -> Value {
    json!({ "musicTwoRowItemRenderer": {
        "title": { "runs": [
            { "text": title, "navigationEndpoint": { "watchEndpoint": { "videoId": id } } }
        ] },
        "subtitle": { "runs": subtitle },
        "thumbnailRenderer": { "musicThumbnailRenderer": { "thumbnail": { "thumbnails": [
            { "url": "https://i.ytimg.com/vi/abc/hq720.jpg", "width": 480 },
        ] } } },
    } })
}

#[test]
fn explore_gives_songs_albums_and_videos_shelves_under_the_websites_titles() {
    let body = explore_answer(vec![
        carousel(
            "New albums & singles",
            vec![
                album_card(
                    "MPREb_one",
                    "Night Shift",
                    vec![text_run("Single"), text_run(" • "), link_run("Lowtide")],
                ),
                album_card(
                    "MPREb_one",
                    "Night Shift (again)",
                    vec![text_run("Single"), text_run(" • "), link_run("Lowtide")],
                ),
                album_card(
                    "MPREb_two",
                    "Tidal",
                    vec![
                        text_run("Album"),
                        text_run(" • "),
                        link_run("Ana"),
                        text_run(" & "),
                        link_run("Ben"),
                    ],
                ),
            ],
        ),
        carousel(
            "Trending",
            vec![
                page_row("trend000001", "Neon Harbor", "Lowtide", "108M views"),
                page_row("trend000002", "Slow Orbit", "Kite", "2.1M views"),
            ],
        ),
        carousel(
            "New music videos",
            vec![video_card(
                "video000001",
                "Paper Planes (Official Video)",
                vec![link_run("Kite"), text_run(" • "), text_run("46M views")],
            )],
        ),
    ]);
    let shelves = parse_explore(&body).unwrap();
    assert_eq!(shelves.len(), 3);
    match &shelves[0] {
        ExploreShelf::Albums { title, albums, .. } => {
            assert_eq!(title, "New albums & singles");
            assert_eq!(albums.len(), 2);
            assert_eq!(albums[0].title, "Night Shift");
            assert_eq!(albums[0].artist, "Lowtide");
            assert_eq!(albums[0].id, "MPREb_one");
            assert_eq!(
                albums[0].thumbnail.as_deref(),
                Some("https://lh3.googleusercontent.com/a=w544-h544-l90-rj")
            );
            assert_eq!(albums[1].artist, "Ana & Ben");
        }
        other => panic!("not an albums shelf: {other:?}"),
    }
    match &shelves[1] {
        ExploreShelf::Songs { title, tracks, .. } => {
            assert_eq!(title, "Trending");
            assert_eq!(tracks[0].key, "yt:trend000001");
            assert_eq!(tracks[0].title, "Neon Harbor");
            assert_eq!(tracks[0].artist, "Lowtide");
            assert_eq!(tracks[0].duration_ms, None);
            assert!(
                tracks[0]
                    .thumbnail
                    .as_deref()
                    .unwrap()
                    .contains("w544-h544")
            );
        }
        other => panic!("not a songs shelf: {other:?}"),
    }
    match &shelves[2] {
        ExploreShelf::Songs { title, tracks, .. } => {
            assert_eq!(title, "New music videos");
            assert_eq!(tracks[0].key, "yt:video000001");
            assert_eq!(tracks[0].artist, "Kite", "the views are not the artist");
        }
        other => panic!("not a songs shelf: {other:?}"),
    }
    let ids: HashSet<String> = shelves
        .iter()
        .map(|s| match s {
            ExploreShelf::Songs { id, .. }
            | ExploreShelf::Albums { id, .. }
            | ExploreShelf::Artists { id, .. }
            | ExploreShelf::Playlists { id, .. } => id.clone(),
        })
        .collect();
    assert_eq!(ids.len(), 3, "every shelf has its own id");
}

#[test]
fn explore_leaves_out_moods_podcasts_and_shelves_with_nothing_usable() {
    let podcast = json!({ "musicResponsiveListItemRenderer": {
        "flexColumns": [
            { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [
                { "text": "Episode 1", "navigationEndpoint": { "watchEndpoint": { "videoId": "pod00000001" } } }
            ] } } },
        ],
        "overlay": { "musicItemThumbnailOverlayRenderer": { "content": { "musicPlayButtonRenderer": {
            "playNavigationEndpoint": { "watchEndpoint": { "videoId": "pod00000001", "watchEndpointMusicSupportedConfigs": {
                "watchEndpointMusicConfig": { "musicVideoType": "MUSIC_VIDEO_TYPE_PODCAST_EPISODE" }
            } } }
        } } } },
    } });
    let body = explore_answer(vec![
        carousel(
            "Moods & genres",
            vec![
                json!({ "musicNavigationButtonRenderer": { "buttonText": { "runs": [ { "text": "Chill" } ] } } }),
            ],
        ),
        carousel(
            "Top episodes",
            vec![
                json!({ "musicMultiRowListItemRenderer": { "title": { "runs": [ { "text": "Ep" } ] } } }),
            ],
        ),
        carousel("Mixed", vec![podcast]),
        carousel("Empty", vec![]),
        json!({ "musicShelfRenderer": { "contents": [] } }),
        json!({ "musicCarouselShelfRenderer": { "contents": [ page_row("noheader0001", "No title", "A", "1 views") ] } }),
        carousel(
            "Bad ids",
            vec![
                page_row("bad id/..", "Bad", "A", "1 views"),
                album_card("UCnotanalbum", "Not an album", vec![link_run("A")]),
            ],
        ),
    ]);
    assert_eq!(parse_explore(&body).unwrap(), [] as [ExploreShelf; 0]);
}

#[test]
fn explore_repeats_are_dropped_and_long_shelves_are_cut() {
    let rows: Vec<Value> = (0..30)
        .map(|i| page_row(&format!("id{i:09}"), &format!("Song {i}"), "A", "1 views"))
        .chain([page_row("id000000000", "Song 0 again", "A", "1 views")])
        .collect();
    let shelves = parse_explore(&explore_answer(vec![carousel("Trending", rows)])).unwrap();
    let ExploreShelf::Songs { tracks, .. } = &shelves[0] else {
        panic!("not songs")
    };
    assert_eq!(tracks.len(), SHELF_MAX);
    assert_eq!(tracks[0].title, "Song 0");
}

#[test]
fn an_explore_answer_in_an_unexpected_shape_is_a_parse_error_but_an_empty_page_is_not() {
    assert!(matches!(
        parse_explore("<html>"),
        Err(SourceError::Parse(_))
    ));
    assert!(matches!(parse_explore("{}"), Err(SourceError::Parse(_))));
    assert_eq!(parse_explore(&explore_answer(vec![])).unwrap(), vec![]);
}

#[test]
fn the_explore_request_asks_for_the_explore_page() {
    let body: Value = serde_json::from_str(&explore_body(UNIX_EPOCH)).unwrap();
    assert_eq!(body["browseId"], "FEmusic_explore");
    assert_eq!(body["context"]["client"]["clientName"], "WEB_REMIX");
    assert!(body.get("query").is_none());
}

#[test]
fn fetching_explore_posts_the_page_and_tells_http_failures_apart() {
    let answer = explore_answer(vec![carousel(
        "Trending",
        vec![page_row(
            "trend000001",
            "Neon Harbor",
            "Lowtide",
            "1M views",
        )],
    )]);
    let (url, request) = testserver::once(200, &answer);
    let shelves = fetch_explore(&url).unwrap();
    assert_eq!(shelves.len(), 1);
    let sent = request.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(sent.starts_with("POST "), "{sent}");
    assert!(sent.contains("FEmusic_explore"), "{sent}");
    assert!(sent.to_lowercase().contains("socs=cai"), "{sent}");

    let (url, _) = testserver::once(429, "{}");
    assert_eq!(fetch_explore(&url), Err(SourceError::RateLimited));
    let (url, _) = testserver::once(500, "{}");
    assert!(matches!(fetch_explore(&url), Err(SourceError::Failed(_))));
    let (url, _) = testserver::once(200, "<html>");
    assert!(matches!(fetch_explore(&url), Err(SourceError::Parse(_))));
}

#[test]
fn a_song_on_a_page_is_found_by_its_title_link_or_its_play_button() {
    let by_button = json!({ "musicResponsiveListItemRenderer": {
        "flexColumns": [
            { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [ text_run("Button") ] } } },
            { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [ link_run("A") ] } } },
        ],
        "overlay": { "musicItemThumbnailOverlayRenderer": { "content": { "musicPlayButtonRenderer": {
            "playNavigationEndpoint": { "watchEndpoint": { "videoId": "button00001" } }
        } } } },
    } });
    let body = explore_answer(vec![carousel(
        "Trending",
        vec![by_button, page_row("link0000001", "Link", "B", "1 views")],
    )]);
    let shelves = parse_explore(&body).unwrap();
    let ExploreShelf::Songs { tracks, .. } = &shelves[0] else {
        panic!("not songs")
    };
    let keys: Vec<&str> = tracks.iter().map(|t| t.key.as_str()).collect();
    assert_eq!(keys, ["yt:button00001", "yt:link0000001"]);
}

#[test]
fn the_direct_requests_switch_is_on_unless_it_says_off() {
    for on in [
        None,
        Some(""),
        Some("  "),
        Some("1"),
        Some("ON"),
        Some("true"),
        Some("yes"),
        Some("maybe"),
    ] {
        assert!(direct_requests_allowed(on), "{on:?}");
    }
    for off in ["0", "off", "OFF", "false", " No "] {
        assert!(!direct_requests_allowed(Some(off)), "{off}");
    }
    assert!(parse_switch("maybe").is_err());
}

// ------------------------------------------------------------- Genres and playlists

fn genre_button(title: &str, params: &str) -> Value {
    json!({ "musicNavigationButtonRenderer": {
        "buttonText": { "runs": [ text_run(title) ] },
        "clickCommand": { "browseEndpoint": { "browseId": GENRE_PAGE, "params": params } },
    } })
}

fn grid(items: Vec<Value>) -> Value {
    json!({ "gridRenderer": { "items": items } })
}

#[test]
fn genres_are_the_buttons_that_open_a_genre_page_each_once_in_the_pages_order() {
    let other = json!({ "musicNavigationButtonRenderer": {
        "buttonText": { "runs": [ text_run("Charts") ] },
        "clickCommand": { "browseEndpoint": { "browseId": "FEmusic_charts", "params": "xyz" } },
    } });
    let body = explore_answer(vec![
        // The personalised pick at the top repeats buttons that come again below.
        grid(vec![genre_button("K-Pop", "ggMPkpop")]),
        grid(vec![genre_button("Chill", "ggMPchill"), other]),
        grid(vec![
            genre_button("K-Pop", "ggMPkpop"),
            genre_button("J-Pop", "ggMPjpop"),
            genre_button("Anime", "ggMPanime"),
            json!({ "musicNavigationButtonRenderer": { "buttonText": { "runs": [ text_run("No link") ] } } }),
            genre_button("Bad token", "has space"),
            genre_button("  ", "ggMPblank"),
        ]),
    ]);
    let genres = parse_genres(&body).unwrap();
    let seen: Vec<(&str, &str)> = genres
        .iter()
        .map(|g| (g.title.as_str(), g.params.as_str()))
        .collect();
    assert_eq!(
        seen,
        [
            ("K-Pop", "ggMPkpop"),
            ("Chill", "ggMPchill"),
            ("J-Pop", "ggMPjpop"),
            ("Anime", "ggMPanime"),
        ]
    );
}

#[test]
fn a_genres_page_without_genre_buttons_is_a_parse_error() {
    assert!(matches!(
        parse_genres(&explore_answer(vec![grid(vec![])])),
        Err(SourceError::Parse(_))
    ));
    assert!(matches!(parse_genres("<html>"), Err(SourceError::Parse(_))));
}

#[test]
fn a_genre_page_gives_playlist_and_song_shelves_and_no_albums() {
    let body = explore_answer(vec![
        carousel(
            "Featured playlists",
            vec![
                album_card(
                    "VLRDCLAK5uy_a",
                    "J-Pop Rising",
                    vec![
                        text_run("Playlist"),
                        text_run(" • "),
                        text_run("YouTube Music"),
                    ],
                ),
                album_card(
                    "VLRDCLAK5uy_a",
                    "J-Pop Rising (again)",
                    vec![text_run("Playlist")],
                ),
                album_card("VLPLabc123", "Anime Openings", vec![text_run("Playlist")]),
                // Not a playlist: a release. Genre pages do not list those.
                album_card("MPREb_x", "Some Album", vec![text_run("Album")]),
            ],
        ),
        carousel(
            "New albums",
            vec![album_card("MPREb_y", "Fresh", vec![text_run("Album")])],
        ),
        carousel(
            "Top songs",
            vec![page_row("song0000001", "Idol", "YOASOBI", "1M views")],
        ),
        json!({ "musicCarouselShelfRenderer": { "contents": [] } }),
        json!({ "gridRenderer": {
            "header": { "gridHeaderRenderer": { "title": { "runs": [ text_run("More picks") ] } } },
            "items": [ album_card("VLPLdef456", "City Pop Nights", vec![link_run("Someone")]) ],
        } }),
    ]);
    let shelves = parse_genre(&body).unwrap();
    assert_eq!(shelves.len(), 3, "{shelves:?}");
    let ExploreShelf::Playlists {
        title, playlists, ..
    } = &shelves[0]
    else {
        panic!("not playlists: {:?}", shelves[0])
    };
    assert_eq!(title, "Featured playlists");
    let ids: Vec<&str> = playlists.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(
        ids,
        ["RDCLAK5uy_a", "PLabc123"],
        "VL is cut off, repeats and releases dropped"
    );
    assert_eq!(
        playlists[0].subtitle, "YouTube Music",
        "the type label is not repeated"
    );
    assert_eq!(playlists[1].subtitle, "");
    assert!(
        playlists[0]
            .thumbnail
            .as_deref()
            .is_some_and(|t| t.contains("w544"))
    );
    assert!(
        matches!(&shelves[1], ExploreShelf::Songs { title, tracks, .. } if title == "Top songs" && tracks.len() == 1)
    );
    let ExploreShelf::Playlists {
        title, playlists, ..
    } = &shelves[2]
    else {
        panic!("not playlists: {:?}", shelves[2])
    };
    assert_eq!(title, "More picks");
    assert_eq!(playlists[0].subtitle, "Someone");
}

#[test]
fn a_genre_page_with_an_unexpected_layout_is_a_parse_error() {
    assert!(matches!(parse_genre("{}"), Err(SourceError::Parse(_))));
}

fn playlist_row(id: Option<&str>, title: &str, artist: &str, length: &str) -> Value {
    let mut r = row(id, title, vec![link_run(artist)]);
    r["musicResponsiveListItemRenderer"]["fixedColumns"] = json!([
        { "musicResponsiveListItemFixedColumnRenderer": { "text": { "runs": [ text_run(length) ] } } }
    ]);
    r
}

#[test]
fn a_playlist_gives_its_playable_songs_in_order_in_either_page_layout() {
    let rows = vec![
        playlist_row(Some("song0000001"), "Idol", "YOASOBI", "3:33"),
        playlist_row(None, "Removed song", "Nobody", "1:00"),
        playlist_row(Some("song0000002"), "Gurenge", "LiSA", "3:57"),
        playlist_row(Some("song0000001"), "Idol (again)", "YOASOBI", "3:33"),
    ];
    // Two-column layout: the list is in the secondary column.
    let two = json!({ "contents": { "twoColumnBrowseResultsRenderer": {
        "tabs": [ { "tabRenderer": { "content": { "sectionListRenderer": { "contents": [ { "musicResponsiveHeaderRenderer": {} } ] } } } } ],
        "secondaryContents": { "sectionListRenderer": { "contents": [ { "musicShelfRenderer": { "contents": rows.clone() } } ] } }
    } } })
    .to_string();
    // Older layout: one column, a playlist shelf.
    let one = json!({ "contents": { "singleColumnBrowseResultsRenderer": { "tabs": [ { "tabRenderer": { "content": {
        "sectionListRenderer": { "contents": [ { "musicPlaylistShelfRenderer": { "contents": rows } } ] }
    } } } ] } } })
    .to_string();
    for body in [two, one] {
        let tracks = parse_playlist(&body).unwrap();
        let seen: Vec<(&str, &str, Option<u64>)> = tracks
            .iter()
            .map(|t| (t.key.as_str(), t.artist.as_str(), t.duration_ms))
            .collect();
        assert_eq!(
            seen,
            [
                ("yt:song0000001", "YOASOBI", Some(213_000)),
                ("yt:song0000002", "LiSA", Some(237_000)),
            ]
        );
    }
}

#[test]
fn a_playlist_page_names_itself_in_its_header() {
    let body = json!({ "contents": { "twoColumnBrowseResultsRenderer": {
        "tabs": [ { "tabRenderer": { "content": { "sectionListRenderer": { "contents": [
            { "musicResponsiveHeaderRenderer": { "title": { "runs": [ text_run("Top 100 Songs Global") ] } } }
        ] } } } } ]
    } } })
    .to_string();
    assert_eq!(
        parse_playlist_title(&body).as_deref(),
        Some("Top 100 Songs Global")
    );
    assert_eq!(parse_playlist_title("{}"), None);
}

#[test]
fn a_playlist_is_cut_at_its_first_page_and_a_page_without_a_list_is_an_error() {
    let rows: Vec<Value> = (0..150)
        .map(|i| playlist_row(Some(&format!("song{i:07}")), "T", "A", "1:00"))
        .collect();
    let body = answer(rows);
    assert_eq!(parse_playlist(&body).unwrap().len(), PLAYLIST_MAX);
    assert!(matches!(parse_playlist("{}"), Err(SourceError::Parse(_))));
}

// ------------------------------------------------------------- hostile answers

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// Every place in `v` (as a path of keys/indices), so one can be picked at random.
fn paths(v: &Value, here: &mut Vec<String>, out: &mut Vec<Vec<String>>) {
    out.push(here.clone());
    match v {
        Value::Object(m) => {
            for (k, c) in m {
                here.push(k.clone());
                paths(c, here, out);
                here.pop();
            }
        }
        Value::Array(a) => {
            for (i, c) in a.iter().enumerate() {
                here.push(i.to_string());
                paths(c, here, out);
                here.pop();
            }
        }
        _ => {}
    }
}

fn replace_at(v: &mut Value, path: &[String], with: Value) {
    let Some((first, rest)) = path.split_first() else {
        *v = with;
        return;
    };
    let child = match v {
        Value::Object(m) => m.get_mut(first),
        Value::Array(a) => first.parse::<usize>().ok().and_then(|i| a.get_mut(i)),
        _ => None,
    };
    if let Some(c) = child {
        replace_at(c, rest, with);
    }
}

#[test]
fn suggestions_are_off_unless_the_setting_says_on() {
    assert!(!suggestions_allowed(None));
    assert!(!suggestions_allowed(Some("")));
    assert!(suggestions_allowed(Some(" 1 ")));
    assert!(suggestions_allowed(Some("On")));
    assert!(!suggestions_allowed(Some("0")));
    assert!(
        !suggestions_allowed(Some("maybe")),
        "an unreadable value keeps the default"
    );
}

#[test]
fn no_parser_panics_on_answers_with_wrong_types_or_odd_values() {
    use std::panic::{AssertUnwindSafe, catch_unwind};
    let songs = answer(vec![
        song("song0000001", "Idol", "YOASOBI", "THE BOOK", "3:33"),
        row(Some("song0000002"), "No artist", vec![]),
    ]);
    let explore = explore_answer(vec![
        carousel(
            "Trending",
            vec![
                page_row("song0000003", "Page song", "Artist", "1M views"),
                album_card(
                    "MPREb_x",
                    "Album",
                    vec![text_run("Album"), text_run(" • "), link_run("A")],
                ),
                video_card(
                    "vid00000001",
                    "Video",
                    vec![link_run("A"), text_run(" • "), text_run("2M views")],
                ),
                album_card("VLPLabc123", "A playlist", vec![text_run("Playlist")]),
            ],
        ),
        json!({ "musicShelfRenderer": { "contents": [ song("song0000004", "Shelf", "B", "C", "1:02:03") ] } }),
    ]);
    let genres = explore_answer(vec![grid(vec![
        genre_button("Pop", "ggMPOg"),
        genre_button("Rock", "ggMPOh"),
    ])]);
    let rows = vec![playlist_row(Some("song0000005"), "Row", "Artist", "3:57")];
    let playlist = json!({ "contents": { "twoColumnBrowseResultsRenderer": {
        "tabs": [ { "tabRenderer": { "content": { "sectionListRenderer": { "contents": [ { "musicResponsiveHeaderRenderer": {} } ] } } } } ],
        "secondaryContents": { "sectionListRenderer": { "contents": [ { "musicShelfRenderer": { "contents": rows } } ] } }
    } } })
    .to_string();

    let odd = || -> Vec<Value> {
        vec![
            Value::Null,
            json!(0),
            json!(-1),
            json!(u64::MAX),
            json!(1.0e308),
            json!(""),
            json!("x"),
            json!(" • "),
            json!("9".repeat(5_000)),
            json!("é\u{0}\u{10FFFF}=w1-h1"),
            json!("https://lh3.googleusercontent.com/=w=h-h=w9999999999999999999-h1"),
            json!([]),
            json!({}),
            json!([null, [], {}]),
            json!({ "text": null, "runs": [null], "url": 5, "width": "wide" }),
        ]
    };

    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let mut worst = Vec::new();
    for (name, body) in [
        ("songs", &songs),
        ("explore", &explore),
        ("genres", &genres),
        ("playlist", &playlist),
    ] {
        let original: Value = serde_json::from_str(body).unwrap();
        let mut all = Vec::new();
        paths(&original, &mut Vec::new(), &mut all);
        for round in 0..1_500 {
            let mut v = original.clone();
            for _ in 0..=rng.below(3) {
                let at = &all[rng.below(all.len())];
                let options = odd();
                let pick = options[rng.below(options.len())].clone();
                replace_at(&mut v, at, pick);
            }
            let text = v.to_string();
            let outcome = catch_unwind(AssertUnwindSafe(|| {
                let _ = parse_songs(&text);
                let _ = parse_explore(&text);
                let _ = parse_genres(&text);
                let _ = parse_genre(&text);
                let _ = parse_playlist(&text);
            }));
            if outcome.is_err() {
                worst.push(format!("{name} round {round}: {text}"));
                if worst.len() >= 3 {
                    break;
                }
            }
        }
    }
    assert!(worst.is_empty(), "a parser panicked on: {worst:#?}");
}

#[test]
fn genre_and_playlist_requests_name_the_page_and_refuse_an_odd_id() {
    let (url, request) = testserver::once(200, &explore_answer(vec![]));
    assert_eq!(fetch_genre(&url, "ggMPkpop"), Ok(vec![]));
    let sent = request.recv().unwrap();
    assert!(sent.contains("FEmusic_moods_and_genres_category"), "{sent}");
    assert!(sent.contains("ggMPkpop"), "{sent}");

    let (url, request) = testserver::once(200, &answer(vec![]));
    assert_eq!(fetch_playlist(&url, "RDCLAK5uy_a"), Ok(vec![]));
    assert!(request.recv().unwrap().contains("VLRDCLAK5uy_a"));

    let (url, request) = testserver::once(200, "{}");
    assert!(matches!(
        fetch_playlist(&url, "a\"b"),
        Err(SourceError::Failed(_))
    ));
    assert!(request.try_recv().is_err(), "nothing was sent");
}

#[test]
fn a_genre_token_that_is_not_a_plain_token_is_refused_before_any_request() {
    // The playlist id is checked the same way (see the test above); the token comes from the page, but it also
    // arrives from the webview (`genre_get`), so it is held to the same shape `parse_genres` accepts.
    let (url, request) = testserver::once(200, &explore_answer(vec![]));
    for bad in ["", "a b", "x\"y", "{}", &"a".repeat(513)] {
        assert!(
            matches!(fetch_genre(&url, bad), Err(SourceError::Failed(_))),
            "{bad:?}"
        );
    }
    assert!(request.try_recv().is_err(), "nothing was sent");
}

#[test]
fn covers_are_enlarged_by_host_not_by_a_piece_of_the_address() {
    for same in [
        "https://example.com/p?u=googleusercontent.com=w60-h60",
        "https://example.com/ggpht.com=w60-h60",
        "https://evil-googleusercontent.com/x=w60-h60",
        "https://googleusercontent.com.evil.example/x=w60-h60",
    ] {
        assert_eq!(enlarge(same), same);
    }
    assert_eq!(
        enlarge("https://lh3.googleusercontent.com:443/x=w60-h60"),
        "https://lh3.googleusercontent.com:443/x=w544-h544"
    );
}

#[test]
fn a_playlist_keeps_the_first_hundred_distinct_songs_in_order_however_long_the_answer_is() {
    // Every song twice in a row, over 300 distinct ones: the first 100 distinct, once each, in order.
    let rows: Vec<Value> = (0..300)
        .flat_map(|i| {
            let id = format!("v{i:010}");
            [
                song(&id, &format!("T{i}"), "A", "Al", "3:20"),
                song(&id, &format!("T{i}"), "A", "Al", "3:20"),
            ]
        })
        .collect();
    let body = answer(rows).replace("musicShelfRenderer", "musicPlaylistShelfRenderer");
    let kept = parse_playlist(&body).unwrap();
    let keys: Vec<&str> = kept.iter().map(|t| t.key.as_str()).collect();
    let want: Vec<String> = (0..100).map(|i| format!("yt:v{i:010}")).collect();
    assert_eq!(keys, want);
}
// ----------------------------------------------------------------- radio

fn radio_item(id: &str, title: &str, artist: &str, length: &str, video_type: &str) -> Value {
    json!({ "playlistPanelVideoRenderer": {
        "videoId": id,
        "title": { "runs": [{ "text": title }] },
        "longBylineText": { "runs": [
            { "text": artist, "navigationEndpoint": { "browseEndpoint": { "browseId": "UCx" } } },
            { "text": " \u{2022} " },
            { "text": "Some Album", "navigationEndpoint": { "browseEndpoint": { "browseId": "MPREb_x" } } },
            { "text": " \u{2022} " },
            { "text": "2021" },
        ] },
        "lengthText": { "runs": [{ "text": length }] },
        "thumbnail": { "thumbnails": [
            { "url": "https://lh3.googleusercontent.com/small=w60-h60", "width": 60, "height": 60 },
            { "url": "https://lh3.googleusercontent.com/big=w544-h544", "width": 544, "height": 544 },
        ] },
        "navigationEndpoint": { "watchEndpoint": { "watchEndpointMusicSupportedConfigs": {
            "watchEndpointMusicConfig": { "musicVideoType": video_type }
        } } },
    } })
}

fn radio_answer(items: &[Value]) -> String {
    json!({ "contents": { "singleColumnMusicWatchNextResultsRenderer": { "tabbedRenderer": {
        "watchNextTabbedResultsRenderer": { "tabs": [{ "tabRenderer": { "content": {
            "musicQueueRenderer": { "content": { "playlistPanelRenderer": { "contents": items } } }
        } } }] }
    } } } })
    .to_string()
}

const SONG: &str = "MUSIC_VIDEO_TYPE_ATV";
const VIDEO: &str = "MUSIC_VIDEO_TYPE_OMV";

#[test]
fn a_radio_row_carries_the_artist_length_cover_and_whether_it_is_a_song() {
    let body = radio_answer(&[radio_item(
        "aaaaaaaaaaa",
        "Neon Harbor",
        "Lowtide",
        "3:45",
        SONG,
    )]);
    let rows = parse_radio(&body).unwrap();
    assert_eq!(rows.len(), 1);
    let (t, song) = &rows[0];
    assert!(*song);
    assert_eq!(
        (t.key.as_str(), t.title.as_str(), t.artist.as_str()),
        ("yt:aaaaaaaaaaa", "Neon Harbor", "Lowtide")
    );
    assert_eq!(t.duration_ms, Some(225_000));
    assert_eq!(
        t.thumbnail.as_deref(),
        Some("https://lh3.googleusercontent.com/big=w544-h544")
    );
    assert_eq!(
        t.album,
        Some(TrackAlbum {
            title: "Some Album".into(),
            id: Some("MPREb_x".into())
        }),
        "the byline's release link"
    );
}

#[test]
fn the_radio_skips_the_seed_and_duplicates_and_keeps_songs_only() {
    let items = [
        radio_item("seedseedsee", "Seed", "A", "3:00", SONG),
        radio_item("bbbbbbbbbbb", "One", "B", "3:01", SONG),
        radio_item("ccccccccccc", "A video", "C", "3:02", VIDEO),
        radio_item("ddddddddddd", "Two", "D", "3:03", SONG),
        radio_item("bbbbbbbbbbb", "One again", "B", "3:01", SONG),
        radio_item("eeeeeeeeeee", "Three", "E", "3:04", SONG),
        radio_item("fffffffffff", "Four", "F", "3:05", SONG),
    ];
    let picked = pick_radio(
        parse_radio(&radio_answer(&items)).unwrap(),
        "seedseedsee",
        3,
    );
    let keys: Vec<&str> = picked.iter().map(|t| t.key.as_str()).collect();
    assert_eq!(keys, ["yt:bbbbbbbbbbb", "yt:ddddddddddd", "yt:eeeeeeeeeee"]);
}

#[test]
fn a_radio_with_hardly_any_songs_is_used_as_it_is() {
    let items = [
        radio_item("seedseedsee", "Seed", "A", "3:00", VIDEO),
        radio_item("bbbbbbbbbbb", "One", "B", "3:01", VIDEO),
        radio_item("ccccccccccc", "Two", "C", "3:02", SONG),
    ];
    let picked = pick_radio(
        parse_radio(&radio_answer(&items)).unwrap(),
        "seedseedsee",
        5,
    );
    assert_eq!(
        picked.len(),
        2,
        "the video stays: there are fewer than three songs"
    );
}

#[test]
fn a_wrapped_row_is_read_and_rows_without_an_id_or_title_are_left_out() {
    // The real shape: the wrapper holds the row as `primaryRenderer.playlistPanelVideoRenderer`.
    let wrapped = json!({ "playlistPanelVideoWrapperRenderer": { "primaryRenderer":
        radio_item("bbbbbbbbbbb", "Wrapped", "B", "2:00", SONG)
    } });
    let no_id = json!({ "playlistPanelVideoRenderer": { "title": { "runs": [{ "text": "x" }] } } });
    let no_title = json!({ "playlistPanelVideoRenderer": { "videoId": "ccccccccccc" } });
    let rows = parse_radio(&radio_answer(&[wrapped, no_id, no_title, json!("junk")])).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0.title, "Wrapped");
}

#[test]
fn a_radio_answer_in_an_unexpected_shape_is_an_error_and_never_a_panic() {
    let empty = radio_answer(&[]);
    for body in ["<html>", "{}", "[]", "null", empty.as_str()] {
        assert!(parse_radio(body).is_err(), "{body}");
    }
}

#[test]
fn asking_for_a_radio_sends_the_radio_request_and_tells_failures_apart() {
    let (url, request) = testserver::once(
        200,
        &radio_answer(&[
            radio_item("seedseedsee", "Seed", "A", "3:00", SONG),
            radio_item("bbbbbbbbbbb", "One", "B", "3:01", SONG),
        ]),
    );
    let found = fetch_radio(&url, "seedseedsee", 5).unwrap();
    assert_eq!(found.len(), 1);
    let sent = request.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(sent.contains("RDAMVMseedseedsee"), "{sent}");
    assert!(sent.contains("\"params\":\"wAEB\""), "{sent}");
    assert!(sent.contains("WEB_REMIX"), "{sent}");

    let (url, _) = testserver::once(429, "{}");
    assert_eq!(
        fetch_radio(&url, "seedseedsee", 5),
        Err(SourceError::RateLimited)
    );
    let (url, _) = testserver::once(500, "{}");
    assert!(matches!(
        fetch_radio(&url, "seedseedsee", 5),
        Err(SourceError::Failed(_))
    ));
    assert!(matches!(
        fetch_radio("http://127.0.0.1:9/x", "not an id", 5),
        Err(SourceError::Failed(_))
    ));
}

#[test]
fn the_banner_is_asked_for_without_a_height_or_a_crop() {
    let base = "https://lh3.googleusercontent.com/abc";
    assert_eq!(
        uncropped(&format!("{base}=w1440-h600-p-l90-rj")),
        format!("{base}=w1440-l90-rj")
    );
    assert_eq!(
        uncropped(&format!("{base}=w540-h225-c-k-no")),
        format!("{base}=w540-k-no")
    );
    assert_eq!(uncropped(&format!("{base}=w1440")), format!("{base}=w1440"));
    // Hiiragi Magnetite's banner: with `dc…` the image service refuses the address (400).
    assert_eq!(
        uncropped(&format!("{base}=w1200-h500-p-l90-rj-dcGXOQaq0G")),
        format!("{base}=w1200-l90-rj")
    );
    // Not a size option list: left alone. A name that merely starts with h is kept.
    assert_eq!(uncropped(&format!("{base}=s900")), format!("{base}=s900"));
    assert_eq!(
        uncropped(&format!("{base}=w1440-hq-l90")),
        format!("{base}=w1440-hq-l90")
    );
    assert_eq!(
        uncropped("https://lh3.googleusercontent.com/plain"),
        "https://lh3.googleusercontent.com/plain"
    );
}

const RADIOHEAD: &str = include_str!("../testdata/artist-radiohead.json");
const KIKUO: &str = include_str!("../testdata/artist-kikuo.json");
const RADIOHEAD_ID: &str = "UCr_iyUANcn9OX_yy9piYoLw";

#[test]
fn an_artist_page_reads_its_top_songs_playlist_for_their_lengths() {
    let list = json!({ "contents": { "singleColumnBrowseResultsRenderer": { "tabs": [ { "tabRenderer": { "content": {
        "sectionListRenderer": { "contents": [ { "musicPlaylistShelfRenderer": { "contents": [
            playlist_row(Some("zFYEYRcjK2g"), "Creep", "Radiohead", "3:58")
        ] } } ] }
    } } } ] } } })
    .to_string();
    let (url, request) = testserver::many(&[(200, RADIOHEAD), (200, &list)]);
    let page = fetch_artist(&url, RADIOHEAD_ID).unwrap();
    assert_eq!(page.top[0].key, "yt:zFYEYRcjK2g");
    assert_eq!(page.top[0].duration_ms, Some(238_000));
    assert_eq!(
        page.top[1].duration_ms, None,
        "not in the list: still unknown"
    );
    assert!(request.recv().unwrap().contains(RADIOHEAD_ID));
    assert!(
        request
            .recv()
            .unwrap()
            .contains("OLAK5uy_mk1BEhFnj4bSlQ2UOpykWxi5amu08QdG8")
    );
}

#[test]
fn top_songs_take_their_lengths_from_the_top_songs_playlist_by_key() {
    let song = |key: &str, ms: Option<u64>| TrackInfo {
        key: key.into(),
        title: key.into(),
        artist: "A".into(),
        duration_ms: ms,
        thumbnail: None,
        album: None,
    };
    let mut top = vec![
        song("yt:a", None),
        song("yt:b", Some(1_000)),
        song("yt:c", None),
    ];
    fill_lengths(
        &mut top,
        &[
            song("yt:c", Some(200_000)),
            song("yt:b", Some(9)),
            song("yt:a", Some(180_000)),
        ],
    );
    assert_eq!(
        top.iter().map(|t| t.duration_ms).collect::<Vec<_>>(),
        [Some(180_000), Some(1_000), Some(200_000)]
    );
    let mut missing = vec![song("yt:z", None)];
    fill_lengths(&mut missing, &[song("yt:a", Some(1))]);
    assert_eq!(missing[0].duration_ms, None);
    assert_eq!(top_songs_list("{}"), None);
}

#[test]
fn a_real_artist_page_gives_its_header_top_songs_and_shelves() {
    let page = parse_artist(RADIOHEAD, RADIOHEAD_ID).unwrap();
    assert_eq!(page.id, RADIOHEAD_ID);
    assert_eq!(page.name, "Radiohead");
    assert_eq!(page.audience.as_deref(), Some("206M monthly audience"));
    let banner = page.banner.unwrap();
    assert!(banner.ends_with("=w1440-l90-rj"), "{banner}");
    assert!(
        page.about
            .unwrap()
            .starts_with("Radiohead are an English rock band")
    );

    assert_eq!(page.top.len(), 3);
    assert_eq!(
        page.top[0].duration_ms, None,
        "the artist page itself gives no lengths"
    );
    assert_eq!(
        top_songs_list(RADIOHEAD).as_deref(),
        Some("OLAK5uy_mk1BEhFnj4bSlQ2UOpykWxi5amu08QdG8")
    );
    assert_eq!(page.top[0].title, "Creep");
    assert_eq!(page.top[0].artist, "Radiohead");
    assert_eq!(page.top[0].key, "yt:zFYEYRcjK2g");

    let titles: Vec<&str> = page
        .shelves
        .iter()
        .map(|s| match s {
            ExploreShelf::Songs { title, .. }
            | ExploreShelf::Albums { title, .. }
            | ExploreShelf::Artists { title, .. }
            | ExploreShelf::Playlists { title, .. } => title.as_str(),
        })
        .collect();
    assert_eq!(
        titles,
        [
            "Albums",
            "Singles & EPs",
            "Videos",
            "Live performances",
            "Featured on",
            "Playlists by Radiohead"
        ]
    );
}

#[test]
fn a_release_page_plays_through_its_album_playlist() {
    // The canonical address names it first.
    let page = json!({
        "microformat": { "microformatDataRenderer": {
            "urlCanonical": "https://music.youtube.com/playlist?list=OLAK5uy_canonical1&feature=x"
        } },
        "header": { "playlistId": "OLAK5uy_elsewhere1" }
    });
    assert_eq!(
        parse_release_playlist(&page.to_string())
            .unwrap()
            .as_deref(),
        Some("OLAK5uy_canonical1")
    );
    // Without it, the page's audio playlist, then a play button's; another kind of playlist is not taken.
    let page = json!({
        "contents": [
            { "watchPlaylistEndpoint": { "playlistId": "RDAMPLsomething" } },
            { "watchPlaylistEndpoint": { "playlistId": "OLAK5uy_button001" } }
        ],
        "background": { "audioPlaylistId": "OLAK5uy_audio0001" }
    });
    assert_eq!(
        parse_release_playlist(&page.to_string())
            .unwrap()
            .as_deref(),
        Some("OLAK5uy_audio0001")
    );
    // A card for another version comes first in key order ("a..." before "z..."), but the release's own songs name
    // its playlist more often.
    let page = json!({
        "a_other_versions": [ { "watchPlaylistEndpoint": { "playlistId": "OLAK5uy_deluxe001" } } ],
        "z_songs": [
            { "watchPlaylistEndpoint": { "playlistId": "RDAMPLsomething" } },
            { "watchEndpoint": { "playlistId": "OLAK5uy_button001" } },
            { "watchEndpoint": { "playlistId": "OLAK5uy_button001" } }
        ]
    });
    assert_eq!(
        parse_release_playlist(&page.to_string())
            .unwrap()
            .as_deref(),
        Some("OLAK5uy_button001")
    );
    // Nothing usable, or something that is not a plain id: none.
    let page = json!({ "playlistId": "OLAK5uy_bad/../x", "x": { "playlistId": "PLnotanalbum" } });
    assert_eq!(parse_release_playlist(&page.to_string()).unwrap(), None);
    assert!(parse_release_playlist("not json").is_err());
    assert!(check_release_id("MPREb_abc-_1").is_ok());
    assert!(check_release_id("OLAK5uy_abc").is_err());
    assert!(check_release_id("MPREb_a b").is_err());
}

#[test]
fn releases_play_through_their_playlist_and_videos_are_songs() {
    let page = parse_artist(RADIOHEAD, RADIOHEAD_ID).unwrap();
    let ExploreShelf::Playlists { playlists, .. } = &page.shelves[0] else {
        panic!("albums are a shelf of playlists");
    };
    assert_eq!(playlists[0].title, "KID A MNESIA");
    assert!(
        playlists[0].id.starts_with("OLAK5uy_"),
        "{}",
        playlists[0].id
    );
    assert_eq!(playlists[0].subtitle, "2021");
    let ExploreShelf::Playlists { playlists, .. } = &page.shelves[1] else {
        panic!();
    };
    assert!(
        playlists[0].subtitle.starts_with("Single"),
        "{}",
        playlists[0].subtitle
    );
    let ExploreShelf::Songs { tracks, .. } = &page.shelves[2] else {
        panic!("videos are a shelf of songs");
    };
    assert_eq!(tracks.len(), 3);
    assert!(tracks.iter().all(|t| t.key.starts_with("yt:")));
    let ExploreShelf::Playlists { playlists, .. } = &page.shelves[4] else {
        panic!();
    };
    assert!(playlists.iter().all(|p| !p.id.starts_with("VL")));
}

#[test]
fn similar_artists_open_by_channel_id() {
    let page = parse_artist(RADIOHEAD, RADIOHEAD_ID).unwrap();
    assert_eq!(page.similar.len(), 3);
    assert_eq!(page.similar[0].name, "Beck");
    assert_eq!(page.similar[0].id, "UC8fxkahdLdfHk8pF1fRYD-w");
    assert_eq!(page.similar[0].subtitle, "2.8M monthly audience");
    assert!(page.similar[0].thumbnail.is_some());
    // Artist cards are not a shelf of their own.
    assert!(
        page.shelves
            .iter()
            .all(|s| !matches!(s, ExploreShelf::Albums { .. }))
    );
}

#[test]
fn a_page_missing_shelves_is_still_a_page() {
    let page = parse_artist(KIKUO, "UCsrf178D7cjgbhrxfcIWcXg").unwrap();
    assert_eq!(page.name, "KIKUO");
    assert_eq!(page.top.len(), 3);
    assert!(page.shelves.iter().all(|s| !matches!(
        s,
        ExploreShelf::Songs { title, .. } if title == "Live performances"
    )));
}

#[test]
fn an_artist_page_in_an_unexpected_shape_is_a_parse_error() {
    assert!(matches!(
        parse_artist("{}", RADIOHEAD_ID),
        Err(SourceError::Parse(_))
    ));
    assert!(matches!(
        parse_artist("not json", RADIOHEAD_ID),
        Err(SourceError::Parse(_))
    ));
    let nameless = json!({ "header": { "musicImmersiveHeaderRenderer": {} } });
    assert!(parse_artist(&nameless.to_string(), RADIOHEAD_ID).is_err());
}

#[test]
fn the_artist_request_browses_the_channel_and_only_channel_ids_are_let_through() {
    let body: Value = serde_json::from_str(&artist_body(RADIOHEAD_ID, SystemTime::now())).unwrap();
    assert_eq!(body["browseId"], RADIOHEAD_ID);
    assert!(check_artist_id(RADIOHEAD_ID).is_ok());
    for bad in ["", "VLPL1", "MPREb_x", "UC\"x", "UC a", "../UC1"] {
        assert!(check_artist_id(bad).is_err(), "{bad}");
    }
}

#[test]
fn an_artist_is_found_by_name_among_the_artists_a_songs_search_credits() {
    let radiohead = include_str!("../testdata/search-radiohead.json");
    assert_eq!(
        find_artist_id(radiohead, "radiohead").as_deref(),
        Some(RADIOHEAD_ID)
    );
    assert_eq!(
        find_artist_id(radiohead, "  Radiohead ").as_deref(),
        Some(RADIOHEAD_ID)
    );
    assert_eq!(find_artist_id(radiohead, "Radio"), None);
    // A song by two artists credits both, each linked.
    let kikuo = include_str!("../testdata/search-kikuo.json");
    assert_eq!(
        find_artist_id(kikuo, "Hatsune Miku").as_deref(),
        Some("UCR29q3hGlpPRDrR1bk_8XqQ")
    );
    assert_eq!(find_artist_id("{}", "x"), None);
    assert_eq!(find_artist_id("nope", "x"), None);
}

// ---- searching videos, artists and playlists

fn text_col(runs: Value) -> Value {
    json!({ "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": runs } } })
}

fn browse_row(id: &str, page: &str, title: &str, details: Value) -> Value {
    json!({ "musicResponsiveListItemRenderer": {
        "navigationEndpoint": { "browseEndpoint": { "browseId": id,
            "browseEndpointContextSupportedConfigs": { "browseEndpointContextMusicConfig": { "pageType": page } } } },
        "thumbnail": { "musicThumbnailRenderer": { "thumbnail": { "thumbnails": [
            { "url": "https://lh3.googleusercontent.com/x=w60-h60", "width": 60, "height": 60 } ] } } },
        "flexColumns": [ text_col(json!([{ "text": title }])), text_col(details) ]
    } })
}

fn video_row(id: &str, title: &str, details: Value) -> Value {
    json!({ "musicResponsiveListItemRenderer": {
        "playlistItemData": { "videoId": id },
        "flexColumns": [ text_col(json!([{ "text": title }])), text_col(details) ]
    } })
}

fn mixed_answer() -> String {
    let dot = json!({ "text": " \u{2022} " });
    json!({ "contents": { "tabbedSearchResultsRenderer": { "tabs": [ { "tabRenderer": { "content": {
        "sectionListRenderer": { "contents": [
            { "musicShelfRenderer": { "contents": [
                browse_row("UCartist000000000000001", "MUSIC_PAGE_TYPE_ARTIST", "Lowtide",
                    json!([{ "text": "Artist" }, dot, { "text": "1.2M subscribers" }])),
                browse_row("MPREb_album", "MUSIC_PAGE_TYPE_ALBUM", "Night Shift",
                    json!([{ "text": "Album" }, dot, { "text": "Lowtide" }])),
                browse_row("VLPLplaylist0001", "MUSIC_PAGE_TYPE_PLAYLIST", "Lowtide essentials",
                    json!([{ "text": "Playlist" }, dot, { "text": "Some User" }, dot, { "text": "25 songs" }])),
            ] } },
            { "musicShelfRenderer": { "contents": [
                video_row("video000001", "Neon Harbor (official video)",
                    json!([{ "text": "Video" }, dot, { "text": "Lowtide", "navigationEndpoint": {} }, dot,
                           { "text": "3M views" }, dot, { "text": "3:45" }])),
                video_row("video000001", "Neon Harbor (official video)", json!([{ "text": "Lowtide" }, dot, { "text": "3:45" }])),
            ] } },
        ] }
    } } } ] } } })
    .to_string()
}

#[test]
fn a_search_answer_gives_songs_videos_artists_and_playlists_but_not_albums() {
    let items = parse_search(&mixed_answer()).unwrap();
    assert_eq!(items.len(), 3, "{items:?}");
    assert!(
        matches!(&items[0], SearchItem::Artist { key, name, thumbnail }
        if key == "yt-channel:UCartist000000000000001" && name == "Lowtide" && thumbnail.is_some())
    );
    assert!(
        matches!(&items[1], SearchItem::Playlist { key, title, uploader, .. }
        if key == "yt-playlist:PLplaylist0001" && title == "Lowtide essentials" && uploader == "Some User")
    );
    assert!(matches!(&items[2], SearchItem::Track(t)
        if t.key == "yt:video000001" && t.title.starts_with("Neon Harbor")
            && t.artist == "Lowtide" && t.duration_ms == Some(225_000)));
}

#[test]
fn rows_with_ids_that_are_not_ids_are_left_out() {
    let dot = json!({ "text": " \u{2022} " });
    let body = json!({ "contents": [ { "musicShelfRenderer": { "contents": [
        browse_row("UC bad id", "MUSIC_PAGE_TYPE_ARTIST", "x", json!([{ "text": "Artist" }])),
        browse_row("VLPL a&b", "MUSIC_PAGE_TYPE_PLAYLIST", "y", json!([{ "text": "Playlist" }, dot])),
        browse_row("UCartist000000000000001", "MUSIC_PAGE_TYPE_ARTIST", "", json!([])),
    ] } } ] })
    .to_string();
    assert_eq!(parse_search(&body).unwrap(), vec![]);
    assert!(parse_search("nope").is_err());
    assert_eq!(parse_search("{}").unwrap(), vec![]);
}

#[test]
fn each_tab_is_asked_with_its_own_value_and_all_with_none() {
    let tabs = [
        (SearchFilter::Videos, Some(VIDEOS_PARAMS)),
        (SearchFilter::Artists, Some(ARTISTS_PARAMS)),
        (SearchFilter::Playlists, Some(PLAYLISTS_PARAMS)),
        (SearchFilter::All, None),
    ];
    for (filter, params) in tabs {
        let (url, request) = testserver::once(200, &mixed_answer());
        let items = fetch_search(&url, "  lowtide ", filter, 20).unwrap();
        assert!(!items.is_empty(), "{filter:?}");
        let sent = request.recv().unwrap();
        let body: Value = serde_json::from_str(sent.split("\r\n\r\n").nth(1).unwrap()).unwrap();
        assert_eq!(body["query"], "lowtide");
        assert_eq!(
            body.get("params").and_then(Value::as_str),
            params,
            "{filter:?}"
        );
    }
}

#[test]
fn only_the_wanted_kind_is_kept_and_at_most_the_limit() {
    let kinds = |filter, limit| -> Vec<&'static str> {
        let (url, _) = testserver::once(200, &mixed_answer());
        fetch_search(&url, "q", filter, limit)
            .unwrap()
            .iter()
            .map(|i| match i {
                SearchItem::Track(_) => "track",
                SearchItem::Artist { .. } => "artist",
                SearchItem::Playlist { .. } => "playlist",
                SearchItem::Album { .. } => "album",
            })
            .collect()
    };
    assert_eq!(kinds(SearchFilter::Videos, 20), ["track"]);
    assert_eq!(kinds(SearchFilter::Artists, 20), ["artist"]);
    assert_eq!(kinds(SearchFilter::Playlists, 20), ["playlist"]);
    assert_eq!(
        kinds(SearchFilter::All, 20),
        ["artist", "playlist", "track"]
    );
    assert_eq!(kinds(SearchFilter::All, 2), ["artist", "playlist"]);
}

#[test]
fn a_tab_that_lists_nothing_is_asked_again_without_a_filter() {
    // The tab's value is no longer the website's: it answers with something else (here nothing at all).
    let (url, request) = testserver::many(&[(200, "{}"), (200, &mixed_answer())]);
    let items = fetch_search(&url, "lowtide", SearchFilter::Artists, 20).unwrap();
    assert_eq!(items.len(), 1);
    assert!(request.recv().unwrap().contains(ARTISTS_PARAMS));
    assert!(!request.recv().unwrap().contains("\"params\""));
    // `All` is already unfiltered: no second request.
    let (url, request) = testserver::many(&[(200, "{}"), (200, &mixed_answer())]);
    assert_eq!(
        fetch_search(&url, "x", SearchFilter::All, 20).unwrap(),
        vec![]
    );
    assert!(request.recv().is_ok());
    assert!(request.try_recv().is_err());
}

#[test]
fn songs_are_not_searched_here() {
    assert!(matches!(
        fetch_search("http://127.0.0.1:9/x", "q", SearchFilter::Songs, 5),
        Err(SourceError::Unsupported(_))
    ));
}

const ALBUMS: &str = include_str!("../testdata/search-albums-radiohead.json");
const CHARTS: &str = include_str!("../testdata/charts-us.json");
const STATION: &str = include_str!("../testdata/station-radiohead.json");

#[test]
fn a_real_album_search_gives_releases_that_play_as_their_own_playlist() {
    let items = parse_search(ALBUMS).unwrap();
    assert_eq!(items.len(), 4);
    let SearchItem::Album {
        key,
        title,
        artist,
        subtitle,
        thumbnail,
    } = &items[0]
    else {
        panic!("{:?}", items[0]);
    };
    assert_eq!(key, "yt-album:OLAK5uy_mRDhp5c2KZe2Penu4PLevXa7z5cBk4DXY");
    assert_eq!(title, "Hail To the Thief");
    assert_eq!(artist, "Radiohead");
    assert_eq!(subtitle, "Album • 2003");
    assert!(
        thumbnail
            .as_deref()
            .is_some_and(|t| t.starts_with("https://"))
    );
    assert!(matches!(&items[1], SearchItem::Album { subtitle, .. } if subtitle == "Single • 1996"));
    assert_eq!(wanted(items.clone(), SearchFilter::Albums), items);
    assert_eq!(wanted(items, SearchFilter::Artists), [] as [SearchItem; 0]);
}

#[test]
fn an_album_search_asks_for_the_websites_albums_tab() {
    let (url, request) = testserver::once(200, ALBUMS);
    let items = fetch_search(&url, " radiohead ", SearchFilter::Albums, 2).unwrap();
    assert_eq!(items.len(), 2);
    let sent = request.recv().unwrap();
    assert!(
        sent.contains(ALBUMS_PARAMS) && sent.contains("\"query\":\"radiohead\""),
        "{sent}"
    );
}

#[test]
fn an_album_row_without_a_playlist_to_play_is_left_out() {
    let mut v: Value = serde_json::from_str(ALBUMS).unwrap();
    let mut shelves = Vec::new();
    collect_keys(&v, &["musicShelfRenderer"], &mut shelves);
    assert_ne!(shelves, [] as [&serde_json::Value; 0]);
    let row = v
        .pointer_mut("/contents/tabbedSearchResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents/0/musicShelfRenderer/contents/0/musicResponsiveListItemRenderer")
        .unwrap();
    row.as_object_mut().unwrap().remove("overlay");
    let items = parse_search(&v.to_string()).unwrap();
    assert_eq!(items.len(), 3);
    assert!(
        items
            .iter()
            .all(|i| i.key() != "yt-album:OLAK5uy_mRDhp5c2KZe2Penu4PLevXa7z5cBk4DXY")
    );
}

#[test]
fn real_charts_give_their_country_the_countries_playlists_and_ranked_artists() {
    let charts = parse_charts(CHARTS).unwrap();
    assert_eq!(
        charts.country,
        Some(ChartCountry {
            code: "US".into(),
            name: "United States".into()
        })
    );
    let codes: Vec<_> = charts.countries.iter().map(|c| c.code.as_str()).collect();
    assert_eq!(codes, ["ZZ", "AR", "AU", "AT", "US"]);
    assert_eq!(charts.countries[0].name, "Global");
    let titles: Vec<_> = charts
        .shelves
        .iter()
        .map(|s| match s {
            ExploreShelf::Playlists {
                title, playlists, ..
            } => {
                assert_eq!(playlists.len(), 4);
                title.as_str()
            }
            ExploreShelf::Artists { title, artists, .. } => {
                assert_eq!(artists.len(), 4);
                title.as_str()
            }
            other => panic!("{other:?}"),
        })
        .collect();
    // The podcast shows are not shown.
    assert_eq!(titles, ["Video charts", "Genres", "Top artists"]);
    let ExploreShelf::Playlists { playlists, .. } = &charts.shelves[0] else {
        unreachable!()
    };
    assert_eq!(playlists[0].id, "PL4fGSI1pDJn4yCNzulPkUbxgr4pl0gmI-");
    assert_eq!(
        playlists[0].title,
        "Top 100 Live Performances - United States"
    );
    let ExploreShelf::Artists { artists, .. } = &charts.shelves[2] else {
        unreachable!()
    };
    assert_eq!(artists[1].name, "Drake");
    assert_eq!(artists[1].id, "UCU6cE7pdJPc6DU2jSrKEsdQ");
    assert!(
        artists[1].subtitle.ends_with("subscribers"),
        "{}",
        artists[1].subtitle
    );
    assert!(
        artists
            .iter()
            .all(|a| a.station.as_deref().is_some_and(|s| s.starts_with("RDEM")))
    );
}

#[test]
fn charts_are_asked_for_a_country_and_a_bad_code_is_refused_before_any_request() {
    let (url, request) = testserver::once(200, CHARTS);
    assert!(fetch_charts(&url, Some("US")).is_ok());
    let sent = request.recv().unwrap();
    assert!(
        sent.contains("FEmusic_charts") && sent.contains("\"selectedValues\":[\"US\"]"),
        "{sent}"
    );
    let (url, request) = testserver::once(200, CHARTS);
    assert!(fetch_charts(&url, None).is_ok());
    assert!(!request.recv().unwrap().contains("formData"));
    for bad in ["us", "USA", "U", "\"}", ""] {
        assert!(
            fetch_charts("http://127.0.0.1:9/x", Some(bad)).is_err(),
            "{bad}"
        );
    }
    assert!(matches!(parse_charts("{}"), Err(SourceError::Parse(_))));
}

#[test]
fn a_country_is_read_from_the_key_of_its_option() {
    assert_eq!(
        country_of_key("EidleHBsb3JlX2NoYXJ0c19jb3VudHJ5X21lbnVfMzE2NzY2NTY3WlogkQEoAQ%3D%3D")
            .as_deref(),
        Some("ZZ")
    );
    assert_eq!(country_of_key("bm90IGEgY291bnRyeQ=="), None);
    assert_eq!(country_of_key("***"), None);
    assert_eq!(base64_decode("aGk_-w").unwrap(), b"hi?\xfb");
    assert_eq!(base64_decode("aGk/+w==").unwrap(), b"hi?\xfb");
}

#[test]
fn an_artist_page_names_the_artists_own_station() {
    let page = parse_artist(RADIOHEAD, RADIOHEAD_ID).unwrap();
    assert_eq!(page.station.as_deref(), Some("RDEMk8jEIzOyB2trfXZrSEVz_Q"));
}

#[test]
fn a_station_plays_its_songs_in_order_and_a_playlist_is_played_as_its_radio() {
    let (url, request) = testserver::once(200, STATION);
    let songs = fetch_station(&url, "RDEMk8jEIzOyB2trfXZrSEVz_Q", 4).unwrap();
    let titles: Vec<_> = songs.iter().map(|t| t.title.as_str()).collect();
    assert_eq!(titles, ["Creep", "One Last Breath", "Yellow", "Kiss Me"]);
    assert_eq!(songs[0].key, "yt:zFYEYRcjK2g");
    let sent = request.recv().unwrap();
    assert!(
        sent.contains("\"playlistId\":\"RDEMk8jEIzOyB2trfXZrSEVz_Q\"") && !sent.contains("videoId"),
        "{sent}"
    );

    assert_eq!(station_id("OLAK5uy_abc").unwrap(), "RDAMPLOLAK5uy_abc");
    assert_eq!(
        station_id("VLPL4fGSI1pDJn4").unwrap(),
        "RDAMPLPL4fGSI1pDJn4"
    );
    assert_eq!(station_id("RDEMx").unwrap(), "RDEMx");
    for bad in ["", "RD", "a b", "x\"y"] {
        assert!(station_id(bad).is_err(), "{bad}");
    }
}

#[test]
fn a_station_of_mostly_videos_is_kept_as_it_is() {
    let t = |id: &str| TrackInfo {
        key: format!("yt:{id}"),
        title: id.into(),
        artist: "a".into(),
        duration_ms: None,
        thumbnail: None,
        album: None,
    };
    let rows = vec![
        (t("v1"), false),
        (t("s1"), true),
        (t("v2"), false),
        (t("s1"), true),
    ];
    let all: Vec<_> = pick_station(rows.clone(), 10)
        .into_iter()
        .map(|t| t.title)
        .collect();
    assert_eq!(all, ["v1", "s1", "v2"]);
    let rows = [rows, vec![(t("s2"), true), (t("s3"), true)]].concat();
    let songs: Vec<_> = pick_station(rows, 10)
        .into_iter()
        .map(|t| t.title)
        .collect();
    assert_eq!(songs, ["s1", "s2", "s3"]);
}

mod song_version_tests {
    use super::*;

    fn song(title: &str, artist: &str) -> SearchItem {
        SearchItem::Track(TrackInfo {
            key: crate::key::youtube("song0000001"),
            title: title.into(),
            artist: artist.into(),
            duration_ms: None,
            thumbnail: Some("https://lh3.googleusercontent.com/art=w544-h544".into()),
            album: None,
        })
    }

    fn found(items: &[SearchItem], title: &str, artist: &str) -> bool {
        matching_song(items, title, artist).is_some()
    }

    #[test]
    fn a_title_keeps_what_names_the_recording_and_drops_what_names_the_video() {
        assert_eq!(
            recording_title("A Thousand Miles (Official Video)"),
            "a thousand miles"
        );
        assert_eq!(
            recording_title("A Thousand Miles [Official Music Video] (HD)"),
            "a thousand miles"
        );
        assert_eq!(
            recording_title("A Thousand Miles - Lyrics"),
            "a thousand miles"
        );
        assert_eq!(
            recording_title("A Thousand Miles | Official Audio"),
            "a thousand miles"
        );
        assert_eq!(
            recording_title("Stereo Hearts (feat. Adam Levine)"),
            "stereo hearts"
        );
        assert_eq!(
            recording_title("A Thousand Miles (Live at Paste)"),
            "a thousand miles live at paste"
        );
        assert_eq!(recording_title("Ghost (Acoustic)"), "ghost acoustic");
        assert_eq!(recording_title("Crush - Remix"), "crush remix");
        assert_eq!(recording_title("Unclosed (paren"), "unclosed paren");
    }

    #[test]
    fn the_same_recording_by_the_same_artist_is_found() {
        let items = [
            song("A Thousand Years", "Christina Perri"),
            song("A Thousand Miles", "Vanessa Carlton"),
        ];
        assert!(found(
            &items,
            "A Thousand Miles (Official Video)",
            "Vanessa Carlton"
        ));
        assert!(found(&items, "A THOUSAND MILES", "vanessa carlton"));
        // An upload by a channel that is not the artist, titled "Artist - Title".
        assert!(found(
            &items,
            "Vanessa Carlton - A Thousand Miles (Lyrics)",
            "2000s Chill Vibes"
        ));
        // A song listed with a second artist is still that artist's song.
        assert!(found(
            &[song("A Thousand Miles", "Vanessa Carlton & Friend")],
            "A Thousand Miles",
            "Vanessa Carlton"
        ));
    }

    #[test]
    fn a_live_or_acoustic_video_another_song_or_another_artist_is_not_found() {
        let studio = [song("A Thousand Miles", "Vanessa Carlton")];
        assert!(!found(
            &studio,
            "A Thousand Miles (Live)",
            "Vanessa Carlton"
        ));
        assert!(!found(
            &studio,
            "A Thousand Miles - Acoustic",
            "Vanessa Carlton"
        ));
        assert!(!found(&studio, "A Thousand Miles", "Someone Else"));
        assert!(!found(&studio, "A Thousand Miles Away", "Vanessa Carlton"));
        assert!(!found(&studio, "A Thousand Miles", UNKNOWN_ARTIST));
        assert!(!found(&studio, "(Official Video)", "Vanessa Carlton"));
        // A live song version is found for a live video.
        let live = [song("A Thousand Miles (Live)", "Vanessa Carlton")];
        assert!(found(
            &live,
            "A Thousand Miles (Live) [Official Video]",
            "Vanessa Carlton"
        ));
    }

    #[test]
    fn a_radio_answer_gives_the_seed_when_it_is_a_song_and_the_paired_song_of_a_video() {
        let row = |id: &str, kind: &str| {
            json!({ "videoId": id, "title": { "runs": [ { "text": "T" } ] },
                "navigationEndpoint": { "watchEndpoint": { "watchEndpointMusicSupportedConfigs": {
                    "watchEndpointMusicConfig": { "musicVideoType": kind } } } } })
        };
        let song = json!({ "contents": { "playlistPanelRenderer": { "contents": [
            { "playlistPanelVideoRenderer": row("abcdefghijk", SONG_VIDEO_TYPE) }
        ] } } })
        .to_string();
        assert_eq!(
            song_in_radio(&song, "abcdefghijk").unwrap().map(|t| t.key),
            Some("yt:abcdefghijk".into())
        );
        // The video may be the primary or the counterpart: the song is taken either way.
        for (primary, other) in [
            ("abcdefghijk", "songversion"),
            ("songversion", "abcdefghijk"),
        ] {
            let kind = |id: &str| {
                if id == "songversion" {
                    SONG_VIDEO_TYPE
                } else {
                    "MUSIC_VIDEO_TYPE_OMV"
                }
            };
            let wrapped = json!({ "contents": { "playlistPanelRenderer": { "contents": [
                { "playlistPanelVideoWrapperRenderer": {
                    "primaryRenderer": { "playlistPanelVideoRenderer": row(primary, kind(primary)) },
                    "counterpart": [ { "counterpartRenderer": { "playlistPanelVideoRenderer": row(other, kind(other)) } } ]
                } }
            ] } } })
            .to_string();
            assert_eq!(
                song_in_radio(&wrapped, "abcdefghijk")
                    .unwrap()
                    .map(|t| t.key),
                Some("yt:songversion".into())
            );
        }
        let upload = json!({ "contents": { "playlistPanelRenderer": { "contents": [
            { "playlistPanelVideoRenderer": row("abcdefghijk", "MUSIC_VIDEO_TYPE_UGC") },
            { "playlistPanelVideoRenderer": row("othersong01", SONG_VIDEO_TYPE) }
        ] } } })
        .to_string();
        assert_eq!(
            song_in_radio(&upload, "abcdefghijk").unwrap(),
            None,
            "another row's song is not its version"
        );
        assert!(song_in_radio("not json", "abcdefghijk").is_err());
    }
}
