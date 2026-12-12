use std::collections::VecDeque;

pub(crate) fn push_bounded<T>(items: &mut Vec<T>, item: T, max_len: usize) {
    if items.len() >= max_len {
        items.remove(0);
    }
    items.push(item);
}

pub(crate) fn push_bounded_deque<T>(items: &mut VecDeque<T>, item: T, max_len: usize) {
    if items.len() >= max_len {
        items.pop_front();
    }
    items.push_back(item);
}
