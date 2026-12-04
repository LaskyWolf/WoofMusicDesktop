//! Trop/Services/PlaylistReorder.swift: the edit that tells YouTube where a
//! moved playlist row is now.

use serde_json::json;
use swiftytube::networking::inner_tube_decode::JsonDict;

pub struct PlaylistReorder;

impl PlaylistReorder {
    /// The edit for the row now at `index`. It names the row above, or the one
    /// below when that has no id. `None` when YouTube gave no id to save the
    /// move with.
    pub fn action(index: usize, set_video_ids: &[Option<String>]) -> Option<JsonDict> {
        let id = |index: Option<usize>| set_video_ids.get(index?)?.as_deref();
        let moved = id(Some(index))?;
        let action = if let Some(above) = id(index.checked_sub(1)) {
            json!({
                "action": "ACTION_MOVE_VIDEO_AFTER",
                "setVideoId": moved,
                "movedSetVideoIdPredecessor": above,
            })
        } else {
            json!({
                "action": "ACTION_MOVE_VIDEO_BEFORE",
                "setVideoId": moved,
                "movedSetVideoIdSuccessor": id(index.checked_add(1))?,
            })
        };
        action.as_object().cloned()
    }

    /// The edits that put YouTube's rows (`saved`) in the page's order: each
    /// row goes after the one above it. Empty when they already are. Rows that
    /// only one side has, or that have no id, don't count.
    pub fn repairs(saved: &[Option<String>], page: &[Option<String>]) -> Vec<JsonDict> {
        let saved: Vec<&str> = saved.iter().flatten().map(String::as_str).collect();
        let page: Vec<&str> = page.iter().flatten().map(String::as_str).collect();
        let wanted: Vec<&str> = page
            .iter()
            .copied()
            .filter(|id| saved.contains(id))
            .collect();
        let now: Vec<&str> = saved
            .iter()
            .copied()
            .filter(|id| page.contains(id))
            .collect();
        if wanted == now {
            return Vec::new();
        }
        wanted
            .windows(2)
            .filter_map(|pair| {
                json!({
                    "action": "ACTION_MOVE_VIDEO_AFTER",
                    "setVideoId": pair[1],
                    "movedSetVideoIdPredecessor": pair[0],
                })
                .as_object()
                .cloned()
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The cases of the mobile app's scripts/check_rules.py.
    #[test]
    fn a_move_names_the_row_above_or_else_below() {
        let action = |index, ids: &[Option<&str>]| {
            let ids: Vec<_> = ids.iter().map(|id| id.map(str::to_owned)).collect();
            PlaylistReorder::action(index, &ids).map(serde_json::Value::Object)
        };
        let after = |id: &str, above: &str| {
            Some(json!({
                "action": "ACTION_MOVE_VIDEO_AFTER",
                "setVideoId": id,
                "movedSetVideoIdPredecessor": above,
            }))
        };
        let before = |id: &str, below: &str| {
            Some(json!({
                "action": "ACTION_MOVE_VIDEO_BEFORE",
                "setVideoId": id,
                "movedSetVideoIdSuccessor": below,
            }))
        };
        let abc = [Some("a"), Some("b"), Some("c")];
        // YouTube kept another order: the page's comes back, row by row.
        let ids = |ids: &[Option<&str>]| -> Vec<_> {
            ids.iter().map(|id| id.map(str::to_owned)).collect()
        };
        let page = ids(&[Some("c"), None, Some("b"), Some("a"), Some("new")]);
        assert!(
            PlaylistReorder::repairs(&ids(&[Some("c"), Some("b"), Some("a")]), &page).is_empty()
        );
        let repairs = PlaylistReorder::repairs(&ids(&[Some("a"), Some("b"), Some("c")]), &page);
        let repairs: Vec<_> = repairs.into_iter().map(serde_json::Value::Object).collect();
        assert_eq!(
            repairs,
            [after("b", "c").unwrap(), after("a", "b").unwrap()]
        );
        assert_eq!(action(2, &abc), after("c", "b"));
        assert_eq!(action(0, &abc), before("a", "b"));
        assert_eq!(action(1, &[None, Some("b"), Some("c")]), before("b", "c"));
        assert_eq!(action(0, &[None, Some("b")]), None);
        assert_eq!(action(0, &[Some("a")]), None);
        assert_eq!(action(0, &[]), None);
    }
}
