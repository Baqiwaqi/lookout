use crate::{
    Capture, Ending, Exchange, Model, Reply, Screen, Task, TurnEvent, describe, task,
    turn::{Turn, run_turn},
};
use anyhow::Result;
use std::future::Future;

const MAX_EXCHANGES: usize = 8;
const MAX_HISTORY_BYTES: usize = 16 * 1024;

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
        on_event: impl FnMut(TurnEvent),
    ) -> Result<Reply> {
        let mut progress = TurnEventGuard::start(on_event);
        let result = run_turn(
            model,
            source,
            &self.history,
            question,
            &[],
            &mut progress.emit,
        )
        .await
        .and_then(Turn::into_reply);
        let event = match &result {
            Ok(reply) => {
                self.remember(question, reply.text());
                TurnEvent::Completed
            }
            Err(_) => TurnEvent::Failed,
        };
        progress.finish(event);
        result
    }

    pub async fn run_task(
        &mut self,
        model: &impl Model,
        screen: &mut impl Screen,
        question: &str,
        stop: impl Future<Output = ()> + Send,
        on_event: impl FnMut(TurnEvent),
    ) -> Task {
        let mut progress = TurnEventGuard::start(on_event);
        let task = task::run(
            model,
            screen,
            &self.history,
            question,
            stop,
            &mut progress.emit,
        )
        .await;
        let event = task_event(task.ending);
        self.remember_task(question, &task, event);
        progress.finish(event);
        task
    }

    fn remember_task(&mut self, question: &str, task: &Task, event: TurnEvent) {
        if !task.steps.is_empty() {
            let answer = format!("{}\n{}", task.result, describe(&task.steps));
            self.remember(question, &answer);
        } else if event == TurnEvent::Completed {
            self.remember(question, &task.result);
        }
    }

    fn remember(&mut self, question: &str, answer: &str) {
        let size = question.len() + answer.len();
        if size > MAX_HISTORY_BYTES {
            self.history.clear();
            return;
        }
        let mut total = size + self.history.iter().map(exchange_size).sum::<usize>();
        while self.history.len() >= MAX_EXCHANGES || total > MAX_HISTORY_BYTES {
            let oldest = self.history.remove(0);
            total -= exchange_size(&oldest);
        }
        self.history.push(Exchange {
            question: question.to_owned(),
            answer: answer.to_owned(),
        });
    }
}

struct TurnEventGuard<F: FnMut(TurnEvent)> {
    emit: F,
    finished: bool,
}

impl<F: FnMut(TurnEvent)> TurnEventGuard<F> {
    fn start(mut emit: F) -> Self {
        emit(TurnEvent::Started);
        Self {
            emit,
            finished: false,
        }
    }

    fn finish(mut self, event: TurnEvent) {
        self.finished = true;
        (self.emit)(event);
    }
}

impl<F: FnMut(TurnEvent)> Drop for TurnEventGuard<F> {
    fn drop(&mut self) {
        if !self.finished {
            (self.emit)(TurnEvent::Cancelled);
        }
    }
}

fn task_event(ending: Ending) -> TurnEvent {
    match ending {
        Ending::Failed => TurnEvent::Failed,
        Ending::Stopped => TurnEvent::Cancelled,
        _ => TurnEvent::Completed,
    }
}

fn exchange_size(exchange: &Exchange) -> usize {
    exchange.question.len() + exchange.answer.len()
}
