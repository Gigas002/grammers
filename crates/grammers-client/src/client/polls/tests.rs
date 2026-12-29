use grammers_tl_types::{Deserializable, Serializable};

use super::*;

#[test]
fn new_poll_and_todo_builders_produce_valid_input_media() {
    let mut poll = NewPoll::new("Best language?", vec!["Rust".into(), "C++".into()]);
    poll.quiz = true;
    poll.correct_answers = Some(vec![0]);
    poll.solution = Some("Memory safety!".into());

    let raw = poll.into_input_media(42);
    assert_eq!(
        tl::enums::InputMedia::from_bytes(&raw.to_bytes()).as_ref(),
        Ok(&raw)
    );
    match raw {
        tl::enums::InputMedia::Poll(p) => {
            let tl::enums::Poll::Poll(inner) = p.poll;
            assert_eq!(inner.id, 42);
            assert!(inner.quiz);
            assert_eq!(inner.answers.len(), 2);
            assert_eq!(p.correct_answers, Some(vec![0]));
            assert_eq!(p.solution.as_deref(), Some("Memory safety!"));
        }
        _ => panic!("expected InputMedia::Poll"),
    }

    let todo = NewTodoList::new("Groceries", vec!["Milk".into(), "Bread".into()]);
    let raw_todo = todo.into_input_media();
    match raw_todo {
        tl::enums::InputMedia::Todo(t) => {
            let tl::enums::TodoList::List(inner) = t.todo;
            assert_eq!(inner.list.len(), 2);
            assert!(inner.others_can_complete);
        }
        _ => panic!("expected InputMedia::Todo"),
    }
}
