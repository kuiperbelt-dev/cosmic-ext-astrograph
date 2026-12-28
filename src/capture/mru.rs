//! Most-recently-activated order of windows.

/// Items in the order they were last activated, newest first.
pub(super) struct Recent<T> {
    order: Vec<T>,
}

impl<T> Default for Recent<T> {
    fn default() -> Self {
        Recent { order: Vec::new() }
    }
}

impl<T: PartialEq> Recent<T> {
    /// Makes `item` the most recent.
    pub fn activated(&mut self, item: T) {
        self.order.retain(|i| *i != item);
        self.order.insert(0, item);
    }

    /// Drops an item that no longer exists.
    pub fn forget(&mut self, item: &T) {
        self.order.retain(|i| i != item);
    }

    /// 0 for the most recent. Items never activated rank after every activated one (all equal).
    pub fn rank(&self, item: &T) -> usize {
        self.order
            .iter()
            .position(|i| i == item)
            .unwrap_or(usize::MAX)
    }
}
