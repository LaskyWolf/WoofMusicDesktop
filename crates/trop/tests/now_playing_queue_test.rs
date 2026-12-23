use trop::network::models::yt_item::SongItem;
use trop::player::now_playing::{PlayerDefaults, Queue, SavedQueue};

fn song(id: &str) -> SongItem {
    SongItem {
        video_id: id.into(),
        title: id.into(),
        ..Default::default()
    }
}

fn unavailable(id: &str) -> SongItem {
    SongItem {
        is_unavailable: Some(true),
        ..song(id)
    }
}

fn ids(queue: &Queue) -> Vec<&str> {
    queue.songs.iter().map(|s| s.video_id.as_str()).collect()
}

fn queue(list: &[&str], index: usize) -> Queue {
    let mut queue = Queue::default();
    queue.set(&list.iter().map(|id| song(id)).collect::<Vec<_>>(), index);
    queue
}

#[test]
fn set_drops_unavailable_songs_and_keeps_the_start() {
    let songs = [song("a"), unavailable("x"), song("b"), unavailable("y")];
    let mut queue = Queue::default();
    for (start, expected) in [(0, 0), (1, 1), (2, 1), (3, 1)] {
        queue.set(&songs, start);
        assert_eq!(ids(&queue), ["a", "b"]);
        assert_eq!(queue.index, expected, "start {start}");
    }
    queue.set(&[unavailable("x")], 0);
    assert!(queue.songs.is_empty());
}

#[test]
fn songs_that_cannot_play_are_passed_over_both_ways() {
    let saved = |song: &SongItem| ["a", "e"].contains(&song.video_id.as_str());
    let mut queue = queue(&["a", "b", "c", "d", "e"], 2);
    assert_eq!(queue.next_index(saved), Some(4));
    assert_eq!(queue.previous_index(saved), Some(0));
    assert_eq!(queue.next_index(|_| true), Some(3));
    assert_eq!(queue.previous_index(|_| true), Some(1));
    queue.index = 4;
    assert_eq!(queue.next_index(saved), None);
    queue.index = 0;
    assert_eq!(queue.previous_index(saved), None);
}

#[test]
fn another_version_also_takes_the_place_from_before_shuffle() {
    let mut queue = queue(&["a", "b", "c"], 1);
    queue.shuffle();
    let current = queue.index;
    queue.replace_current(song("video"));
    assert_eq!(queue.songs[current].video_id, "video");
    queue.unshuffle();
    assert_eq!(ids(&queue), ["a", "video", "c"]);
    assert_eq!(queue.index, 1);
}

#[test]
fn play_next_songs_line_up_after_the_current_one() {
    let mut queue = queue(&["a", "b", "c"], 0);
    queue.enqueue_next(song("n1"));
    queue.enqueue_next(song("n2"));
    assert_eq!(ids(&queue), ["a", "n1", "n2", "b", "c"]);
}

#[test]
fn radio_keeps_play_next_songs() {
    let mut queue = queue(&["a", "b"], 0);
    queue.enqueue_next(song("n1"));
    queue.replace_with_radio(&[song("a"), song("r1"), song("r2")], 0);
    assert_eq!(ids(&queue), ["a", "n1", "r1", "r2"]);
}

#[test]
fn shuffle_keeps_the_current_song_and_unshuffle_restores_the_order() {
    let list: Vec<String> = (0..30).map(|i| i.to_string()).collect();
    let list: Vec<&str> = list.iter().map(String::as_str).collect();
    let mut queue = queue(&list, 5);
    queue.shuffle();
    assert!(queue.is_shuffle_on);
    assert_eq!(queue.index, 5);
    assert_eq!(&ids(&queue)[..6], &list[..6]);
    let mut sorted = ids(&queue);
    sorted.sort();
    let mut expected = list.clone();
    expected.sort();
    assert_eq!(sorted, expected);

    queue.move_to(9);
    let current = queue.song().unwrap().video_id.clone();
    queue.append(&[song("late")]);
    queue.unshuffle();
    assert!(!queue.is_shuffle_on);
    assert_eq!(queue.song().unwrap().video_id, current);
    assert_eq!(&ids(&queue)[..30], &list[..]);
    assert_eq!(ids(&queue)[30], "late");
}

#[test]
fn unshuffle_stays_on_a_play_next_song() {
    let mut queue = queue(&["a", "b", "c", "d"], 1);
    queue.shuffle();
    queue.enqueue_next(song("next"));
    queue.move_to(2);
    assert_eq!(queue.song().unwrap().video_id, "next");
    queue.unshuffle();
    assert_eq!(queue.song().unwrap().video_id, "next");
    assert_eq!(ids(&queue), ["a", "b", "next", "c", "d"]);
}

#[test]
fn remove_and_move_keep_the_current_song() {
    let mut queue = queue(&["a", "b", "c", "d"], 2);
    queue.remove(0);
    assert_eq!((ids(&queue), queue.index), (vec!["b", "c", "d"], 1));
    queue.remove(1); // the current song stays
    assert_eq!(queue.songs.len(), 3);
    queue.move_song(2, 0);
    assert_eq!((ids(&queue), queue.index), (vec!["d", "b", "c"], 2));
    queue.move_song(2, 0);
    assert_eq!((ids(&queue), queue.index), (vec!["c", "d", "b"], 0));
}

#[test]
fn a_saved_queue_comes_back_with_its_song_play_next_and_shuffle() {
    let mut queue = Queue::default();
    queue.set(&[song("a"), song("b"), song("c")], 0);
    queue.enqueue_next(song("n"));
    queue.is_shuffle_on = true;
    let saved = queue.saved();
    assert!(queue.is_saved_as(&saved));

    let path = std::env::temp_dir().join(format!("woof-queue-{}.json", std::process::id()));
    saved.save(&path).unwrap();
    let restored = Queue::restored(&SavedQueue::load(&path)).unwrap();
    assert!(restored.is_saved_as(&saved));
    let next = restored.next_index(|_| true).unwrap();
    assert_eq!(restored.songs[next].video_id, "n");

    // An empty queue removes the file, like Swift removing its keys.
    SavedQueue::default().save(&path).unwrap();
    assert!(!path.exists());
    assert!(Queue::restored(&SavedQueue::load(&path)).is_none());
}

#[test]
fn a_restored_index_is_clamped_and_a_stale_play_next_dropped() {
    let saved = SavedQueue {
        songs: vec![song("a"), song("b")],
        index: 9,
        play_next_end: Some(1),
        is_shuffle_on: false,
        is_radio: false,
    };
    let queue = Queue::restored(&saved).unwrap();
    assert_eq!(queue.index, 1);
    assert_eq!(queue.saved().play_next_end, None);
}

#[test]
fn a_song_removed_while_shuffled_stays_removed_after_unshuffle() {
    let mut queue = queue(&["a", "b", "c", "d", "e"], 0);
    queue.shuffle();
    let removed = ids(&queue)[2].to_owned();
    queue.remove(2);
    queue.unshuffle();
    assert_eq!(queue.songs.len(), 4);
    assert!(!ids(&queue).contains(&removed.as_str()));
}

#[test]
fn queue_edge_cases_do_not_panic() {
    let mut empty = Queue::default();
    empty.move_song(0, 0);
    empty.remove(0);
    empty.shuffle();
    empty.unshuffle();
    assert!(empty.song().is_none());
    assert_eq!(empty.next_index(|_| true), None);
    assert_eq!(empty.previous_index(|_| true), None);

    let mut one = queue(&["a"], 0);
    one.shuffle();
    one.move_song(0, 0);
    one.move_song(0, 5);
    one.remove(0);
    one.unshuffle();
    assert_eq!((ids(&one), one.index), (vec!["a"], 0));
}

/// A settings file from before the board keeps its settings.
#[test]
fn player_defaults_without_a_board_still_load() {
    let saved = PlayerDefaults {
        volume: 0.4,
        board: Some(vec![("queue".into(), "tall".into())]),
        ..PlayerDefaults::default()
    };
    let mut json = serde_json::to_value(&saved).unwrap();
    assert!(
        json.as_object_mut()
            .unwrap()
            .remove("desktop.board")
            .is_some()
    );
    let old: PlayerDefaults = serde_json::from_value(json).unwrap();
    assert_eq!((old.volume, old.board), (0.4, None));
}

#[test]
fn only_a_radio_with_few_songs_left_is_ending() {
    let list = ["a", "b", "c", "d", "e", "f", "g", "h"];
    let songs = list.map(song);
    let mut radio = queue(&list, 0);
    assert!(!radio.is_radio_ending(), "a playlist ends");
    radio.replace_with_radio(&songs, 0);
    assert!(!radio.is_radio_ending(), "7 songs left");
    radio.move_to(1);
    assert!(!radio.is_radio_ending(), "6 songs left");
    radio.move_to(2);
    assert!(radio.is_radio_ending(), "5 songs left");
    radio.shuffle();
    assert!(radio.is_radio, "shuffled, it's still a radio");
    // The app opens again: the radio goes on.
    let restored = Queue::restored(&radio.saved()).unwrap();
    assert!(restored.is_radio && restored.is_saved_as(&radio.saved()));
    // Something else plays.
    radio.set(&songs, 7);
    assert!(!radio.is_radio_ending());
    assert!(!Queue::default().is_radio_ending());
}

#[test]
fn a_radio_adds_each_new_song_once() {
    let queue = queue(&["a", "b"], 0);
    let found = vec![song("b"), song("c"), unavailable("x"), song("c"), song("d")];
    let new: Vec<String> = (queue.new_songs(found).into_iter())
        .map(|song| song.video_id)
        .collect();
    assert_eq!(new, ["c", "d"]);
}

#[test]
fn a_queue_saved_before_radios_were_kept_still_opens() {
    let old = r#"{"songs":[],"index":0,"play_next_end":null,"is_shuffle_on":true}"#;
    let saved: SavedQueue = serde_json::from_str(old).unwrap();
    assert!(saved.is_shuffle_on && !saved.is_radio);
}
