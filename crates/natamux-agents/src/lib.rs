//! Agents of the Rust daemon (L1): how each agent is started (`agent-launch.ts`), the hook files
//! its start writes, workspace trust, and the skills an agent finds (`agent-skills.ts`). Part 4
//! adds the adapters that read the hooks, and usage.

pub mod claude_version;
pub mod custom;
pub mod git_files;
pub mod hook_agents;
pub mod hook_files;
pub mod hook_origin;
mod hook_rules;
pub mod hooks;
pub mod launch;
pub mod launch_ask;
pub mod launch_isolation;
mod launch_platform;
pub mod launch_policy;
pub mod own_programs;
mod paths;
pub mod sign_in;
pub mod skill_list;
pub mod skill_resolve;
pub mod skills;
#[cfg(test)]
mod test_support;
pub mod trust;
pub mod usage;
