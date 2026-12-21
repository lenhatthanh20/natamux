//! The id of a subtask's question to its parent: `<subtask id>/q<n>`, n from 1
//! (design-delegation section 5).

use super::task::is_task_id;

/// The subtask of a question id. None when the id is malformed.
pub fn subtask_of(question_id: &str) -> Option<&str> {
    let (task_id, number) = question_id.split_once("/q")?;
    let whole = !number.is_empty()
        && !number.starts_with('0')
        && number.bytes().all(|byte| byte.is_ascii_digit());
    (whole && is_task_id(task_id)).then_some(task_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_question_id_as_its_subtask_and_a_number_from_1() {
        assert_eq!(subtask_of("T-0512/q3"), Some("T-0512"));
        assert_eq!(subtask_of("ABC-7/q10"), Some("ABC-7"));
        for bad in [
            "T-0512",
            "T-0512/q",
            "T-0512/q0",
            "T-0512/q01",
            "T-0512/qx",
            "nope/q1",
            "/q1",
        ] {
            assert_eq!(subtask_of(bad), None, "{bad}");
        }
    }
}
