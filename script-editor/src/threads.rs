//! Changes what scenes do to a thread, in the thread's file.
//!
//! Only the lines of one entry in the `scenes` list are written. The result is read again
//! first, and is only used when it says exactly what was meant, so a file that is laid out
//! differently is left alone.

use anyhow::{Context, Result, ensure};

use crate::blocks::{quoted, split_file};
use crate::insight::{Moment, Thread};

/// A change to the scenes of a thread.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    Add(Moment),
    Replace(Moment, Moment),
    Remove(Moment),
}

/// The facts at the top of a file, without the dashes around them.
pub fn facts(raw: &str) -> &str {
    split_file(raw).0.trim().trim_matches('-')
}

/// What the facts of a thread say.
pub fn read(front: &str) -> Result<Thread> {
    serde_saphyr::from_str(front).map_err(|_| anyhow::anyhow!("the thread's file can't be read"))
}

fn written(moment: &Moment, indent: usize) -> Vec<String> {
    let space = " ".repeat(indent);
    let mut lines = vec![
        format!("{space}- scene: {}", quoted(&moment.scene)),
        format!("{space}  effect: {}", moment.effect.code()),
    ];
    for (key, text) in [("beat", &moment.beat), ("note", &moment.note)] {
        if !text.is_empty() {
            lines.push(format!("{space}  {key}: {}", quoted(text)));
        }
    }
    lines
}

/// The file of a thread with one change made to it.
pub fn edit(raw: &str, change: &Change) -> Result<String> {
    let mut thread = read(facts(raw))?;
    let mut lines: Vec<String> = raw.split('\n').map(str::to_string).collect();
    let list = lines.iter().position(|line| line.starts_with("scenes:"));
    let list = list.context("the thread's file has no list of scenes")?;
    let ends = |line: &String| !line.starts_with([' ', '-']) || line.starts_with("---");
    let end = lines[list + 1..].iter().position(ends);
    let end = end.map_or(lines.len(), |end| list + 1 + end);
    // Where each entry starts, and where the last one ends
    let indent = |line: &str| line.len() - line.trim_start().len();
    let first = if end > list + 1 {
        indent(&lines[list + 1])
    } else {
        2
    };
    let mut starts: Vec<usize> = (list + 1..end)
        .filter(|at| indent(&lines[*at]) == first && lines[*at].trim_start().starts_with("- "))
        .collect();
    starts.push(end);

    let find = |moment: &Moment| {
        let at = thread.scenes.iter().position(|other| other == moment);
        at.filter(|at| at + 1 < starts.len())
            .context("this was changed somewhere else in the meantime")
    };
    match change {
        Change::Add(moment) => {
            lines.splice(end..end, written(moment, first));
            thread.scenes.push(moment.clone());
        }
        Change::Replace(was, now) => {
            let at = find(was)?;
            lines.splice(starts[at]..starts[at + 1], written(now, first));
            thread.scenes[at] = now.clone();
        }
        Change::Remove(moment) => {
            let at = find(moment)?;
            lines.drain(starts[at]..starts[at + 1]);
            thread.scenes.remove(at);
        }
    }
    lines[list] = if thread.scenes.is_empty() {
        "scenes: []".into()
    } else {
        "scenes:".into()
    };
    let next = lines.join("\n");
    ensure!(
        read(facts(&next)).is_ok_and(|now| now == thread),
        "the thread's file is laid out in a way wReady can't change"
    );
    Ok(next)
}

/// The file of a new thread that touches no scenes yet.
pub fn create(project: &str, title: &str, description: &str, character: Option<&str>) -> String {
    let description = match description {
        "" => String::new(),
        text => format!("description: {}\n", quoted(text)),
    };
    let characters = match character {
        Some(id) => format!("characters:\n  - {}\n", quoted(id)),
        None => String::new(),
    };
    format!(
        "---\ntitle: {}\nproject: {}\n{description}{characters}scenes: []\n---\n",
        quoted(title),
        quoted(project)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::insight::Effect;

    fn moment(scene: &str, effect: Effect, note: &str) -> Moment {
        Moment {
            scene: scene.into(),
            effect,
            beat: String::new(),
            note: note.into(),
        }
    }

    #[test]
    fn a_thread_can_be_marked_changed_and_cleared() {
        let empty = create("show", "A \"new\" thread: yes", "", Some("show/john"));
        let first = moment("show/a", Effect::Opens, "Why: \"this\" #1\\n");
        let second = moment("show/b", Effect::Advances, "");
        let one = edit(&empty, &Change::Add(first.clone())).unwrap();
        let two = edit(&one, &Change::Add(second.clone())).unwrap();
        assert_eq!(
            read(facts(&two)).unwrap().scenes,
            [first.clone(), second.clone()]
        );

        let closes = moment("show/a", Effect::Closes, "Done");
        let changed = edit(&two, &Change::Replace(first.clone(), closes.clone())).unwrap();
        assert_eq!(
            read(facts(&changed)).unwrap().scenes,
            [closes, second.clone()]
        );
        assert!(edit(&changed, &Change::Remove(first.clone())).is_err());

        // Taking everything away again gives the same file
        assert_eq!(edit(&two, &Change::Remove(second)).unwrap(), one);
        assert_eq!(edit(&one, &Change::Remove(first)).unwrap(), empty);
    }

    #[test]
    fn the_rest_of_the_file_stays_as_it_was() {
        let raw = "---\ntitle: T # mine\nscenes:\n- scene: a\n  effect: opens\n  note: >\n    Two\n    lines\n- scene: b\n  effect: closes\nnotes: later\n---\n\nscenes: text\n";
        let first = read(facts(raw)).unwrap().scenes[0].clone();
        let now = moment("a", Effect::Setup, "x");
        assert_eq!(
            edit(raw, &Change::Replace(first, now)).unwrap(),
            "---\ntitle: T # mine\nscenes:\n- scene: \"a\"\n  effect: setup\n  note: \"x\"\n- scene: b\n  effect: closes\nnotes: later\n---\n\nscenes: text\n"
        );
    }

    #[test]
    fn a_file_with_another_layout_is_left_alone() {
        let raw = "---\ntitle: T\nscenes: [{scene: a, effect: opens}]\n---\n";
        let add = Change::Add(moment("b", Effect::Closes, ""));
        assert!(edit(raw, &add).is_err());
    }

    #[test]
    fn every_real_thread_can_be_changed_and_put_back() {
        let folder = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../src/content/scripts/her-majestys-displeasure/threads"
        );
        let mut seen = 0;
        for file in std::fs::read_dir(folder).unwrap() {
            let raw = std::fs::read_to_string(file.unwrap().path()).unwrap();
            let new = moment("somewhere", Effect::Reopens, "Note");
            let added = edit(&raw, &Change::Add(new.clone())).unwrap();
            assert_eq!(edit(&added, &Change::Remove(new.clone())).unwrap(), raw);
            for was in read(facts(&raw)).unwrap().scenes {
                let changed = edit(&raw, &Change::Replace(was.clone(), new.clone())).unwrap();
                assert_eq!(
                    edit(&changed, &Change::Replace(new.clone(), was)).unwrap(),
                    raw
                );
                seen += 1;
            }
        }
        assert!(seen > 300);
    }
}
