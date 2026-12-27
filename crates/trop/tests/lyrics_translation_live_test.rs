//! Downloads two real translation models (57 MB) and translates with them.
//! Run with: cargo test -p trop --test lyrics_translation_live_test -- --ignored --nocapture

use std::sync::atomic::{AtomicU64, Ordering};

use trop::player::lyrics::translator::{self, Outcome};

#[tokio::test(flavor = "multi_thread")]
#[ignore = "downloads from Mozilla"]
async fn a_japanese_song_is_translated_into_italian() {
    let lines = [
        "雨の降る夜に君を待っていた",
        "",
        "さよならは言わないで",
        "OK",
        "さよならは言わないで",
    ]
    .map(str::to_owned);
    translator::remove_downloads();
    let first = translator::translate(&lines, "it").unwrap();
    let Outcome::Missing { route, bytes } = first else {
        panic!("nothing was downloaded yet: {first:?}");
    };
    assert_eq!((route.from, route.to), ("ja", "it"));
    let done = AtomicU64::new(0);
    let http = reqwest::Client::new();
    translator::download(&http, route, &done).await.unwrap();
    assert_eq!(done.load(Ordering::Relaxed), bytes);
    let Outcome::Lines(translated) = translator::translate(&lines, "it").unwrap() else {
        panic!("everything is here now");
    };
    println!("{translated:#?}");
    assert!(translated[0].as_ref().unwrap().contains("pioggia"));
    assert_eq!(translated[1], None);
    assert_eq!(translated[2], translated[4]);
    assert_eq!(translator::translate(&lines, "ja"), Ok(Outcome::Nothing));
    assert!(translator::size_on_disk() > bytes);
}
