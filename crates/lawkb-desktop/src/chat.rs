#![cfg_attr(not(feature = "gpui-ui"), allow(dead_code))]
//! In-memory sessions. The active session's UI/display state is owned by the view;
//! parked sessions keep their exact input entities and reading handles.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub type SessionId = u64;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedChat {
    pub id: SessionId,
    pub questions: Vec<String>,
    pub responses: Vec<Option<String>>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChatArchive {
    pub schema_version: u32,
    pub active: SessionId,
    pub sessions: Vec<SavedChat>,
}

impl ChatArchive {
    pub fn validate(&self) -> bool {
        let mut ids = BTreeSet::new();
        self.schema_version == 1
            && !self.sessions.is_empty()
            && self.sessions.iter().all(|s| {
                s.id > 0
                    && s.id < u64::MAX - 1
                    && ids.insert(s.id)
                    && s.questions.len() == s.responses.len()
            })
            && ids.contains(&self.active)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RequestKind {
    Search,
    Preview,
    Answer,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RequestTarget {
    pub session: SessionId,
    pub turn: usize,
    pub kind: RequestKind,
}

pub struct Requests {
    next: u64,
    pending: BTreeMap<u64, RequestTarget>,
}
impl Default for Requests {
    fn default() -> Self {
        Self {
            next: 1,
            pending: BTreeMap::new(),
        }
    }
}
impl Requests {
    pub fn start(&mut self, target: RequestTarget) -> u64 {
        // A newer request of the same kind in one conversation supersedes its
        // old events, without affecting another conversation's work.
        self.pending
            .retain(|_, old| old.session != target.session || old.kind != target.kind);
        let id = self.next;
        self.next = self.next.checked_add(1).expect("request id exhausted");
        self.pending.insert(id, target);
        id
    }
    pub fn pending_search(&self, session: SessionId) -> bool {
        self.pending
            .values()
            .any(|r| r.session == session && r.kind == RequestKind::Search)
    }
    pub fn pending_preview(&self, session: SessionId) -> bool {
        self.pending
            .values()
            .any(|r| r.session == session && r.kind == RequestKind::Preview)
    }
    pub fn route(&mut self, id: u64, terminal: bool) -> Option<RequestTarget> {
        if terminal {
            self.pending.remove(&id)
        } else {
            self.pending.get(&id).copied()
        }
    }
    pub fn stop(&mut self, id: u64) {
        self.pending.remove(&id);
    }
    pub fn reset_workspace(&mut self) {
        self.pending.clear();
    }
    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }
}

pub struct Session<T> {
    pub id: SessionId,
    pub title: String,
    pub questions: Vec<String>,
    pub responses: Vec<Option<String>>,
    context: BTreeSet<usize>,
    parked: Option<T>,
}

pub struct ChatBook<T> {
    sessions: Vec<Session<T>>,
    active: SessionId,
    next: SessionId,
}

fn title(question: &str) -> String {
    let mut title: String = question.chars().take(32).collect();
    if question.chars().count() > 32 {
        title.push('…');
    }
    title
}

impl<T> Default for ChatBook<T> {
    fn default() -> Self {
        Self {
            sessions: vec![Session {
                id: 1,
                title: "新对话 1".into(),
                questions: Vec::new(),
                responses: Vec::new(),
                context: BTreeSet::new(),
                parked: None,
            }],
            active: 1,
            next: 2,
        }
    }
}

impl<T> ChatBook<T> {
    pub fn active(&self) -> SessionId {
        self.active
    }

    pub fn visible(&self, filter: &str) -> impl Iterator<Item = &Session<T>> {
        let filter = filter.trim().to_lowercase();
        self.sessions.iter().rev().filter(move |s| {
            filter.is_empty()
                || s.title.to_lowercase().contains(&filter)
                || s.questions
                    .iter()
                    .any(|q| q.to_lowercase().contains(&filter))
        })
    }

    pub fn record_question(&mut self, question: String) -> usize {
        let session = self
            .sessions
            .iter_mut()
            .find(|s| s.id == self.active)
            .expect("active session exists");
        if session.questions.is_empty() {
            session.title = title(&question);
        }
        // A repeat query can update retrieval results without duplicating a title.
        if session.questions.last() != Some(&question) {
            session.questions.push(question);
            session.responses.push(None);
        }
        session.context.clear();
        session.questions.len() - 1
    }

    pub fn set_context(&mut self, index: usize, included: bool) {
        let session = self
            .sessions
            .iter_mut()
            .find(|s| s.id == self.active)
            .unwrap();
        if included && index < session.questions.len() {
            session.context.insert(index);
        } else {
            session.context.remove(&index);
        }
    }

    pub fn active_responses(&self) -> &[Option<String>] {
        &self
            .sessions
            .iter()
            .find(|s| s.id == self.active)
            .unwrap()
            .responses
    }

    pub fn included_context(&self, index: usize) -> bool {
        self.sessions
            .iter()
            .find(|s| s.id == self.active)
            .unwrap()
            .context
            .contains(&index)
    }

    /// Only the explicitly selected earlier questions, visibly separated from
    /// the new question. Draft output and unselected history are never included.
    pub fn contextual_question(&self, question: &str) -> String {
        let session = self.sessions.iter().find(|s| s.id == self.active).unwrap();
        if session.context.is_empty() {
            return question.to_owned();
        }
        let context = session
            .context
            .iter()
            .filter_map(|&i| session.questions.get(i))
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join("\n");
        format!("选中的历史问题：\n{context}\n当前问题：{question}")
    }

    pub fn record_response(&mut self, session: SessionId, index: usize, response: String) {
        if let Some(turn) = self
            .sessions
            .iter_mut()
            .find(|s| s.id == session)
            .and_then(|s| s.responses.get_mut(index))
        {
            *turn = Some(response);
        }
    }

    pub fn archive(&self) -> ChatArchive {
        ChatArchive {
            schema_version: 1,
            active: self.active,
            sessions: self
                .sessions
                .iter()
                .map(|s| SavedChat {
                    id: s.id,
                    questions: s.questions.clone(),
                    responses: s.responses.clone(),
                })
                .collect(),
        }
    }

    pub fn restore(archive: ChatArchive, mut make_parked: impl FnMut() -> T) -> Option<Self> {
        if !archive.validate() {
            return None;
        }
        let active = archive.active;
        let next = archive.sessions.iter().map(|s| s.id).max()? + 1;
        let sessions = archive
            .sessions
            .into_iter()
            .map(|s| Session {
                id: s.id,
                title: s
                    .questions
                    .first()
                    .map_or_else(|| format!("新对话 {}", s.id), |q| title(q)),
                questions: s.questions,
                responses: s.responses,
                context: BTreeSet::new(),
                parked: if s.id == active {
                    None
                } else {
                    Some(make_parked())
                },
            })
            .collect();
        Some(Self {
            sessions,
            active,
            next,
        })
    }

    pub fn active_questions(&self) -> &[String] {
        &self
            .sessions
            .iter()
            .find(|s| s.id == self.active)
            .expect("active session exists")
            .questions
    }

    pub fn parked_mut(&mut self, id: SessionId) -> Option<&mut T> {
        self.sessions
            .iter_mut()
            .find(|s| s.id == id)
            .and_then(|s| s.parked.as_mut())
    }

    pub fn can_switch(&self, id: SessionId) -> bool {
        self.sessions
            .iter()
            .any(|s| s.id == id && s.parked.is_some())
    }

    pub fn switch(&mut self, id: SessionId, current: T) -> Result<T, T> {
        let Some(next) = self
            .sessions
            .iter_mut()
            .find(|s| s.id == id)
            .and_then(|s| s.parked.take())
        else {
            return Err(current);
        };
        self.park_current(current);
        self.active = id;
        Ok(next)
    }

    fn park_current(&mut self, current: T) {
        let previous = self
            .sessions
            .iter_mut()
            .find(|s| s.id == self.active)
            .expect("active session exists");
        debug_assert!(previous.parked.is_none());
        previous.parked = Some(current);
    }

    fn append_empty(&mut self) {
        let id = self.next;
        self.next = self.next.checked_add(1).expect("session id exhausted");
        self.active = id;
        self.sessions.push(Session {
            id,
            title: format!("新对话 {id}"),
            questions: Vec::new(),
            responses: Vec::new(),
            context: BTreeSet::new(),
            parked: None,
        });
    }

    pub fn new_session(&mut self, current: T) {
        self.park_current(current);
        self.append_empty();
    }

    /// Drop all prior workspace state; session ids are never reused.
    pub fn reset_workspace(&mut self) {
        self.sessions.clear();
        self.append_empty();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switches_without_losing_draft_or_reader_position() {
        let mut book = ChatBook::default();
        let first = book.active();
        book.record_question("劳动合同解除".into());
        book.new_session(("draft A", 87));
        let second = book.active();
        book.record_question("租房合同".into());
        assert_eq!(book.switch(first, ("draft B", 4)), Ok(("draft A", 87)));
        assert_eq!(book.active_questions(), ["劳动合同解除"]);
        assert_eq!(book.switch(second, ("changed", 101)), Ok(("draft B", 4)));
        assert_eq!(book.active_questions(), ["租房合同"]);
        assert_eq!(book.switch(second, ("stay", 0)), Err(("stay", 0)));
    }

    #[test]
    fn preview_pending_is_scoped_to_the_session_and_terminal_result() {
        let book = ChatBook::<()>::default();
        let session = book.active();
        let mut requests = Requests::default();
        let target = RequestTarget {
            session,
            turn: 0,
            kind: RequestKind::Preview,
        };
        let id = requests.start(target);
        assert!(requests.pending_preview(session));
        assert!(!requests.pending_search(session));
        assert_eq!(requests.route(id, false), Some(target));
        assert!(requests.pending_preview(session));
        assert_eq!(requests.route(id, true), Some(target));
        assert!(!requests.pending_preview(session));
        let id = requests.start(target);
        requests.stop(id);
        assert!(!requests.pending_preview(session));
    }

    #[test]
    fn request_ids_route_across_sessions_and_never_reuse_after_workspace_reset() {
        let mut requests = Requests::default();
        let left = RequestTarget {
            session: 1,
            turn: 0,
            kind: RequestKind::Search,
        };
        let right = RequestTarget {
            session: 2,
            turn: 0,
            kind: RequestKind::Answer,
        };
        let old = requests.start(left);
        let other = requests.start(right);
        assert!(requests.pending_search(left.session));
        assert!(!requests.pending_search(right.session));
        let fresh = requests.start(RequestTarget { turn: 1, ..left });
        assert_eq!(requests.route(old, true), None);
        assert_eq!(requests.route(other, false), Some(right));
        assert_eq!(requests.route(fresh, true).unwrap().turn, 1);
        requests.stop(other);
        assert_eq!(requests.route(other, true), None);
        let before = requests.start(left);
        requests.reset_workspace();
        assert!(!requests.pending_search(left.session));
        assert_eq!(requests.route(before, true), None);
        assert!(requests.start(left) > before);
    }

    #[test]
    fn history_is_restorable_but_context_is_only_explicit_and_ephemeral() {
        let mut book = ChatBook::<()>::default();
        book.record_question("先前甲问题".into());
        book.record_response(book.active(), 0, "先前草稿".into());
        book.record_question("不应加入的乙".into());
        assert_eq!(book.contextual_question("追问"), "追问");
        book.set_context(0, true);
        let new_query = book.contextual_question("追问");
        assert!(new_query.contains("先前甲问题"));
        assert!(!new_query.contains("不应加入的乙") && !new_query.contains("先前草稿"));
        book.set_context(0, false);
        assert_eq!(book.contextual_question("追问"), "追问");
        book.set_context(1, true);
        let restored = ChatBook::<()>::restore(book.archive(), || ()).unwrap();
        assert_eq!(restored.contextual_question("下一问"), "下一问");
        assert_eq!(restored.active_responses()[0].as_deref(), Some("先前草稿"));
        let mut invalid = restored.archive();
        invalid.sessions[0].responses.clear();
        assert!(ChatBook::<()>::restore(invalid, || ()).is_none());
    }
    #[test]
    fn finds_session_by_question_and_drops_it_on_workspace_switch() {
        let mut book = ChatBook::default();
        let old = book.active();
        book.record_question("First Chinese law".into());
        book.record_question("合同法".into());
        book.new_session(());
        assert_eq!(book.visible("CHINESE").next().unwrap().id, old);
        assert_eq!(book.visible("合同").count(), 1);
        book.reset_workspace();
        assert_eq!(book.visible("合同").count(), 0);
        assert_ne!(book.active(), old);
        assert!(!book.can_switch(old));
        assert_eq!(book.active_questions(), [] as [String; 0]);
    }
}
