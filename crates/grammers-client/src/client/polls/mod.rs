// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Opt-in polls, quizzes, votes, and Layer 238 to-do list wrappers.

#![cfg(feature = "polls")]

use grammers_mtsender::InvocationError;
use grammers_session::types::{PeerId, PeerRef};
use grammers_tl_types as tl;

use super::Client;
use crate::message::{InputMessage, Message};
use crate::utils::generate_random_id;

/// Builder for a new Telegram poll or quiz (`InputMediaPoll`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewPoll {
    pub question: String,
    pub answers: Vec<String>,
    pub public_voters: bool,
    pub multiple_choice: bool,
    pub quiz: bool,
    pub correct_answers: Option<Vec<i32>>,
    pub solution: Option<String>,
    pub close_period: Option<i32>,
    pub close_date: Option<i32>,
}

impl NewPoll {
    /// Start building a poll with a question and answer option labels.
    pub fn new(question: impl Into<String>, answers: Vec<String>) -> Self {
        Self {
            question: question.into(),
            answers,
            public_voters: false,
            multiple_choice: false,
            quiz: false,
            correct_answers: None,
            solution: None,
            close_period: None,
            close_date: None,
        }
    }

    /// Encode this builder into a raw [`tl::enums::InputMedia`] with the supplied `poll_id`.
    pub fn into_input_media(self, poll_id: i64) -> tl::enums::InputMedia {
        let answers = self
            .answers
            .into_iter()
            .enumerate()
            .map(|(idx, text)| {
                tl::types::PollAnswer {
                    text: tl::types::TextWithEntities {
                        text,
                        entities: Vec::new(),
                    }
                    .into(),
                    option: vec![idx as u8],
                    media: None,
                    added_by: None,
                    date: None,
                }
                .into()
            })
            .collect();

        let poll = tl::types::Poll {
            id: poll_id,
            closed: false,
            public_voters: self.public_voters,
            multiple_choice: self.multiple_choice,
            quiz: self.quiz,
            open_answers: false,
            revoting_disabled: false,
            shuffle_answers: false,
            hide_results_until_close: false,
            creator: true,
            subscribers_only: false,
            question: tl::types::TextWithEntities {
                text: self.question,
                entities: Vec::new(),
            }
            .into(),
            answers,
            close_period: self.close_period,
            close_date: self.close_date,
            countries_iso2: None,
            hash: 0,
        };

        tl::types::InputMediaPoll {
            poll: poll.into(),
            correct_answers: self.correct_answers,
            attached_media: None,
            // Both must be present if one is.
            solution_entities: self.solution.is_some().then(Vec::new),
            solution: self.solution,
            solution_media: None,
        }
        .into()
    }
}

/// One voter entry returned by [`Client::poll_votes`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PollVoteEntry {
    pub peer_id: PeerId,
    pub options: Vec<Vec<u8>>,
    pub date: i32,
}

impl From<tl::enums::MessagePeerVote> for PollVoteEntry {
    fn from(raw: tl::enums::MessagePeerVote) -> Self {
        match raw {
            tl::enums::MessagePeerVote::Vote(v) => Self {
                peer_id: v.peer.into(),
                options: vec![v.option],
                date: v.date,
            },
            tl::enums::MessagePeerVote::InputOption(v) => Self {
                peer_id: v.peer.into(),
                options: Vec::new(),
                date: v.date,
            },
            tl::enums::MessagePeerVote::Multiple(v) => Self {
                peer_id: v.peer.into(),
                options: v.options,
                date: v.date,
            },
        }
    }
}

/// Paginated voter list returned by [`Client::poll_votes`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PollVotesPage {
    pub count: i32,
    pub votes: Vec<PollVoteEntry>,
    pub next_offset: Option<String>,
}

/// Builder for a Layer 238 collaborative to-do list (`InputMediaTodo`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewTodoList {
    pub title: String,
    pub items: Vec<String>,
    pub others_can_append: bool,
    pub others_can_complete: bool,
}

impl NewTodoList {
    /// Start building a collaborative to-do list.
    pub fn new(title: impl Into<String>, items: Vec<String>) -> Self {
        Self {
            title: title.into(),
            items,
            others_can_append: false,
            others_can_complete: true,
        }
    }

    /// Encode this builder into a raw [`tl::enums::InputMedia`].
    pub fn into_input_media(self) -> tl::enums::InputMedia {
        let list = self
            .items
            .into_iter()
            .enumerate()
            .map(|(idx, text)| {
                tl::types::TodoItem {
                    id: (idx + 1) as i32,
                    title: tl::types::TextWithEntities {
                        text,
                        entities: Vec::new(),
                    }
                    .into(),
                }
                .into()
            })
            .collect();

        tl::types::InputMediaTodo {
            todo: tl::types::TodoList {
                others_can_append: self.others_can_append,
                others_can_complete: self.others_can_complete,
                title: tl::types::TextWithEntities {
                    text: self.title,
                    entities: Vec::new(),
                }
                .into(),
                list,
            }
            .into(),
        }
        .into()
    }
}

impl Client {
    /// Send a poll or quiz to `peer`.
    pub async fn send_poll<C: Into<PeerRef>>(
        &self,
        peer: C,
        poll: NewPoll,
        reply_to: Option<i32>,
        silent: bool,
    ) -> Result<Message, InvocationError> {
        let media = poll.into_input_media(generate_random_id());
        let input = InputMessage::new()
            .reply_to(reply_to)
            .silent(silent)
            .media(media);
        self.send_message(peer, input).await
    }

    /// Cast or retract a vote on a poll (`messages.sendVote`).
    ///
    /// Pass an empty `options` slice to retract an existing vote.
    pub async fn send_vote<C: Into<PeerRef>>(
        &self,
        peer: C,
        message_id: i32,
        options: Vec<Vec<u8>>,
    ) -> Result<(), InvocationError> {
        self.invoke(&tl::functions::messages::SendVote {
            peer: peer.into().into(),
            msg_id: message_id,
            options,
        })
        .await
        .map(drop)
    }

    /// Refresh poll results (`messages.getPollResults`).
    pub async fn poll_results<C: Into<PeerRef>>(
        &self,
        peer: C,
        message_id: i32,
    ) -> Result<tl::enums::Updates, InvocationError> {
        self.invoke(&tl::functions::messages::GetPollResults {
            peer: peer.into().into(),
            msg_id: message_id,
            poll_hash: 0,
        })
        .await
    }

    /// List voters on a public poll (`messages.getPollVotes`).
    pub async fn poll_votes<C: Into<PeerRef>>(
        &self,
        peer: C,
        message_id: i32,
        option: Option<Vec<u8>>,
        offset: Option<String>,
        limit: i32,
    ) -> Result<PollVotesPage, InvocationError> {
        let tl::enums::messages::VotesList::List(list) = self
            .invoke(&tl::functions::messages::GetPollVotes {
                peer: peer.into().into(),
                id: message_id,
                option,
                offset,
                limit: limit.clamp(1, 100),
            })
            .await?;

        let _ = self.build_peer_map(list.users, list.chats).await;
        Ok(PollVotesPage {
            count: list.count,
            votes: list.votes.into_iter().map(Into::into).collect(),
            next_offset: list.next_offset,
        })
    }

    /// Close an open poll by editing its message with `closed = true`.
    pub async fn close_poll<C: Into<PeerRef>>(
        &self,
        peer: C,
        message_id: i32,
        mut poll: tl::types::Poll,
    ) -> Result<(), InvocationError> {
        poll.closed = true;
        let media = tl::types::InputMediaPoll {
            poll: poll.into(),
            correct_answers: None,
            attached_media: None,
            solution: None,
            solution_entities: None,
            solution_media: None,
        };
        self.edit_message(peer, message_id, InputMessage::new().media(media))
            .await
    }

    /// Send a collaborative to-do list (`InputMediaTodo`).
    pub async fn send_todo_list<C: Into<PeerRef>>(
        &self,
        peer: C,
        todo: NewTodoList,
        reply_to: Option<i32>,
        silent: bool,
    ) -> Result<Message, InvocationError> {
        let input = InputMessage::new()
            .reply_to(reply_to)
            .silent(silent)
            .media(todo.into_input_media());
        self.send_message(peer, input).await
    }

    /// Mark items completed or uncompleted on a to-do list (`messages.toggleTodoCompleted`).
    pub async fn toggle_todo_completed<C: Into<PeerRef>>(
        &self,
        peer: C,
        message_id: i32,
        completed: Vec<i32>,
        incompleted: Vec<i32>,
    ) -> Result<(), InvocationError> {
        self.invoke(&tl::functions::messages::ToggleTodoCompleted {
            peer: peer.into().into(),
            msg_id: message_id,
            completed,
            incompleted,
        })
        .await
        .map(drop)
    }

    /// Append new items to an existing to-do list (`messages.appendTodoList`).
    pub async fn append_todo_list<C: Into<PeerRef>>(
        &self,
        peer: C,
        message_id: i32,
        items: Vec<(i32, String)>,
    ) -> Result<(), InvocationError> {
        let list = items
            .into_iter()
            .map(|(id, text)| {
                tl::types::TodoItem {
                    id,
                    title: tl::types::TextWithEntities {
                        text,
                        entities: Vec::new(),
                    }
                    .into(),
                }
                .into()
            })
            .collect();

        self.invoke(&tl::functions::messages::AppendTodoList {
            peer: peer.into().into(),
            msg_id: message_id,
            list,
        })
        .await
        .map(drop)
    }
}

#[cfg(test)]
mod tests;
