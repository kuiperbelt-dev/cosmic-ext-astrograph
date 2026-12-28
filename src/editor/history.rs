//! Undo and redo as whole-document snapshots. A document is a list of small marks, so a snapshot is cheap.

use super::marks::Doc;

#[derive(Default)]
pub struct History {
    undo: Vec<Doc>,
    redo: Vec<Doc>,
}

impl History {
    /// Remembers `before` as the state a change started from. Redo is forgotten.
    pub fn record(&mut self, before: Doc) {
        self.undo.push(before);
        self.redo.clear();
    }

    /// Steps `doc` back one change. Returns false when there is none.
    pub fn undo(&mut self, doc: &mut Doc) -> bool {
        match self.undo.pop() {
            Some(prev) => {
                self.redo.push(std::mem::replace(doc, prev));
                true
            }
            None => false,
        }
    }

    pub fn redo(&mut self, doc: &mut Doc) -> bool {
        match self.redo.pop() {
            Some(next) => {
                self.undo.push(std::mem::replace(doc, next));
                true
            }
            None => false,
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}
