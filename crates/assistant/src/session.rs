use crate::{
    Capture, Ending, Exchange, Model, Reply, Screen, Task, TurnEvent, describe, task,
    turn::run_turn,
};
use anyhow::Result;
use std::future::Future;

const MAX_EXCHANGES: usize = 8;
const MAX_HISTORY_BYTES: usize = 16 * 1024;

struct TurnEventGuard<F: FnMut(TurnEvent)> {
    emit: F,
    finished: bool,
}

impl<F: FnMut(TurnEvent)> Drop for TurnEventGuard<F> {
    fn drop(&mut self) {
        if !self.finished {
            (self.emit)(TurnEvent::Cancelled);
        }
    }
}

#[derive(Default)]
pub struct Session {
    history: Vec<Exchange>,
}

impl Session {
    pub fn history(&self) -> &[Exchange] {
        &self.history
    }

    pub async fn ask(
        &mut self,
        model: &impl Model,
        source: Option<&impl Capture>,
        question: &str,
        mut on_event: impl FnMut(TurnEvent),
    ) -> Result<Reply> {
        on_event(TurnEvent::Started);
        let mut progress = TurnEventGuard {
            emit: on_event,
            finished: false,
        };
        let result = run_turn(
            model,
            source,
            &self.history,
            question,
            &[],
            &mut progress.emit,
        )
        .await;
        let event = match &result {
            Ok(reply) => {
                self.remember(question, reply.text());
                TurnEvent::Completed
            }
            Err(_) => TurnEvent::Failed,
        };
        progress.finished = true;
        (progress.emit)(event);
        result
    }

    pub async fn run_task(
        &mut self,
        model: &impl Model,
        screen: &mut impl Screen,
        question: &str,
        stop: impl Future<Output = ()> + Send,
        mut on_event: impl FnMut(TurnEvent),
    ) -> Task {
        on_event(TurnEvent::Started);
        let mut progress = TurnEventGuard {
            emit: on_event,
            finished: false,
        };
        let task = task::run(
            model,
            screen,
            &self.history,
            question,
            stop,
            &mut progress.emit,
        )
        .await;
        let event = match task.ending {
            Ending::Failed => TurnEvent::Failed,
            Ending::Stopped => TurnEvent::Cancelled,
            _ => TurnEvent::Completed,
        };
        if !task.steps.is_empty() {
            let answer = format!("{}\n{}", task.result, describe(&task.steps));
            self.remember(question, &answer);
        } else if event == TurnEvent::Completed {
            self.remember(question, &task.result);
        }
        progress.finished = true;
        (progress.emit)(event);
        task
    }

    fn remember(&mut self, question: &str, answer: &str) {
        let size = question.len() + answer.len();
        if size > MAX_HISTORY_BYTES {
            self.history.clear();
            return;
        }
        let mut total = size
            + self
                .history
                .iter()
                .map(|pair| pair.question.len() + pair.answer.len())
                .sum::<usize>();
        while self.history.len() >= MAX_EXCHANGES || total > MAX_HISTORY_BYTES {
            let oldest = self.history.remove(0);
            total -= oldest.question.len() + oldest.answer.len();
        }
        self.history.push(Exchange {
            question: question.to_owned(),
            answer: answer.to_owned(),
        });
    }
}
