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

    /// A second parent, T-0600, whose subtask T-0603 asks T-0603/q1.
    #[cfg(test)]
    pub fn show_second_parent(&self) {
        let mut data = self.data();
        let copies: Vec<Task> = data
            .tasks
            .iter()
            .filter(|task| ["T-0500", "T-0503"].contains(&task.id.as_str()))
            .cloned()
            .map(|mut task| {
                task.id = task.id.replace("T-05", "T-06");
                task.parent_id = task.parent_id.map(|id| id.replace("T-05", "T-06"));
                for question in &mut task.questions {
                    question.id = question.id.replace("T-05", "T-06");
                }
                task
            })
            .collect();
        data.tasks.extend(copies);
        if let Some(list) = data.terminals.get("T-0500").cloned() {
            data.terminals.insert("T-0600".into(), list);
        }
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
