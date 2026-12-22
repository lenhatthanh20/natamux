//! The fake's subtasks and their questions to the parent: a parent with five subtasks, one of which
//! asks, and `POST /tasks/:parent/answers`. The data is `fake_questions.json`.

use std::collections::BTreeMap;

use natamux_client::DashboardEvent;
use natamux_proto::events::task_event::StoredEvent;
use natamux_proto::tasks::open_question::AnsweredQuestion;
use natamux_proto::tasks::task::Task;
use natamux_proto::terminals::list::TerminalList;
use serde_json::{Value, json};

use super::{Answer, FakeDaemon};

const SEED: &str = include_str!("fake_questions.json");

impl FakeDaemon {
    /// The project, tasks, logs and terminals of the seed, in place of the dashboard's.
    pub fn show_questions(&self) {
        let seed: Value = serde_json::from_str(SEED).unwrap_or(Value::Null);
        let tasks: Vec<Task> = part!(seed, "tasks");
        let events: BTreeMap<String, Vec<StoredEvent>> = part!(seed, "events");
        let terminals: BTreeMap<String, TerminalList> = part!(seed, "terminals");
        let mut data = self.data();
        data.repos = part!(seed, "repos");
        data.tasks = tasks;
        data.events.extend(events);
        data.terminals.extend(terminals);
        let repos = data.repos_event();
        data.send(repos);
        data.tasks_changed();
    }

    /// The first answer counts, as in the daemon. A question no task has open was answered by the
    /// parent before.
    pub fn answer_question(&self, question: &str, answer: &str) -> Answer<AnsweredQuestion> {
        let mut data = self.data();
        #[cfg(test)]
        data.hooks.failure("answer_question")?;
        let asker = data.tasks.iter_mut().find_map(|task| {
            let at = task.questions.iter().position(|open| open.id == question)?;
            task.questions.remove(at);
            Some(task.id.clone())
        });
        let Some(asker) = asker else {
            return Ok(AnsweredQuestion {
                answered: false,
                by: "parent".into(),
            });
        };
        let payload = json!({ "id": question, "by": "owner", "answer": answer });
        data.record(&asker, "human", "question.answered", payload);
        let logged = DashboardEvent::TaskLogged { task_id: asker };
        data.send(logged);
        data.tasks_changed();
        Ok(AnsweredQuestion {
            answered: true,
            by: "owner".into(),
        })
    }
}
